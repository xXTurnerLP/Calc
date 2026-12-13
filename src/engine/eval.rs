//! AST -> Value.

use super::Error;
use super::lexer::{Op, Tok, lex};
use super::parser::{Expr, Kind, op_symbol, parse};
use super::value::Value;
use dashu::base::{Abs, BitTest, CubicRoot, Gcd, SquareRoot, UnsignedAbs};
use dashu::float::round::mode::HalfAway;
use dashu::float::{Context, DBig, FpResult};
use dashu::integer::{IBig, UBig};
use dashu::rational::RBig;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AngleUnit {
    #[default]
    Deg,
    Rad,
    Grad,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub angle: AngleUnit,
    /// Significant digits shown for inexact results.
    pub digits: usize,
    /// Results larger than this many bits are refused instead of freezing the app (R-10).
    pub max_bits: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            angle: AngleUnit::Deg,
            digits: 64,
            max_bits: 1 << 22, // ~1.26 million decimal digits
        }
    }
}

/// Extra digits computed beyond what's displayed, so rounding noise never shows.
const GUARD_DIGITS: usize = 10;

/// What an expression can refer to besides built-in names (R-11).
pub struct Env<'a> {
    /// The previous result, used by `ans` and leading-operator chaining.
    pub ans: Option<&'a Value>,
    pub vars: &'a HashMap<String, Value>,
    /// Results of the history steps the input refers to as `#id` (see `step_refs`).
    pub steps: &'a HashMap<i64, Value>,
}

/// A successful evaluation. `assign` is the variable name for `name = expr`.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub value: Value,
    pub assign: Option<String>,
}

/// Evaluate `src` with no variables or history steps. `ans` is the previous result.
#[cfg(test)]
pub fn eval(src: &str, ans: Option<&Value>, settings: &Settings) -> Result<Value, Error> {
    let none = (HashMap::new(), HashMap::new());
    let env = Env {
        ans,
        vars: &none.0,
        steps: &none.1,
    };
    eval_in(src, &env, settings).map(|o| o.value)
}

pub fn eval_in(src: &str, env: &Env, settings: &Settings) -> Result<Outcome, Error> {
    let tokens = lex(src)?;
    let expr = parse(&tokens, src.len())?;
    let ev = Evaluator {
        env,
        settings,
        prec: settings.digits + GUARD_DIGITS,
    };
    let assign = match &expr.kind {
        Kind::Assign {
            name, name_span, ..
        } if is_builtin(name) => {
            return Err(Error::new(
                format!("'{name}' is a built-in name, pick another"),
                name_span.clone(),
            ));
        }
        Kind::Assign { name, .. } => Some(name.clone()),
        _ => None,
    };
    let value = ev.eval(&expr)?;
    Ok(Outcome { value, assign })
}

/// The history step ids `src` refers to as `#id`, so the caller can look them up for `Env`.
pub fn step_refs(src: &str) -> Vec<i64> {
    let tokens = lex(src).unwrap_or_default();
    tokens
        .into_iter()
        .filter_map(|t| match t.tok {
            Tok::Step(id) => Some(id),
            _ => None,
        })
        .collect()
}

type Res = Result<Value, Error>;

struct Evaluator<'a> {
    env: &'a Env<'a>,
    settings: &'a Settings,
    /// Working precision in significant decimal digits.
    prec: usize,
}

impl Evaluator<'_> {
    fn eval(&self, e: &Expr) -> Res {
        match &e.kind {
            Kind::Num(n) => Ok(Value::Exact(n.clone())),
            Kind::Ans => self.ans(&e.span),
            Kind::Ident(name) => self.constant(name, &e.span),
            Kind::Unary(op, x) => {
                let v = self.eval(x)?;
                self.unary(*op, v, &x.span)
            }
            Kind::Binary(op, a, b) => {
                let (va, vb) = (self.eval(a)?, self.eval(b)?);
                self.binary(*op, va, vb, &a.span, &b.span)
            }
            Kind::Call(name, args) => self.call(name, args, &e.span),
            Kind::Step(id) => self
                .env
                .steps
                .get(id)
                .cloned()
                .ok_or_else(|| Error::new(format!("no step #{id}"), e.span.clone())),
            Kind::Assign { value, .. } => self.eval(value),
            Kind::Unit(x, unit) => {
                let bytes = Value::from(unit.bytes as i64);
                self.binary(Op::Mul, self.eval(x)?, bytes, &x.span, &e.span)
            }
            Kind::In(x, unit) => {
                let bytes = Value::from(unit.bytes as i64);
                self.binary(Op::Div, self.eval(x)?, bytes, &x.span, &e.span)
            }
        }
    }

    fn ans(&self, span: &Range<usize>) -> Res {
        self.env
            .ans
            .cloned()
            .ok_or_else(|| Error::new("no previous result to continue from", span.clone()))
    }

    fn constant(&self, name: &str, span: &Range<usize>) -> Res {
        match name {
            "pi" | "π" => Ok(Value::Approx(DBig::pi(self.prec))),
            "tau" | "τ" => Ok(Value::Approx(DBig::pi(self.prec) * DBig::from(2))),
            "e" => Ok(Value::Approx(DBig::e(self.prec))),
            "ans" => self.ans(span),
            _ if is_function(name) => Err(Error::new(format!("{name} needs (…)"), span.clone())),
            _ if self.env.vars.contains_key(name) => Ok(self.env.vars[name].clone()),
            _ => Err(Error::new(format!("unknown name '{name}'"), span.clone())),
        }
    }

    fn ctx(&self) -> Context<HalfAway> {
        Context::new(self.prec)
    }

    fn approx(&self, v: &Value) -> DBig {
        v.to_dbig(self.prec)
    }

    fn int(&self, v: &Value, what: &str, span: &Range<usize>) -> Result<IBig, Error> {
        v.to_int()
            .ok_or_else(|| Error::new(format!("{what} needs a whole number"), span.clone()))
    }

    fn fp(&self, r: FpResult<DBig>, what: &str, span: &Range<usize>) -> Res {
        r.map(|r| Value::Approx(r.value()))
            .map_err(|_| Error::new(format!("{what} is undefined here"), span.clone()))
    }

    fn too_large(&self, bits: f64, span: &Range<usize>) -> Result<(), Error> {
        if bits > self.settings.max_bits as f64 {
            let digits = bits * std::f64::consts::LOG10_2;
            return Err(Error::new(
                format!("result would have about {digits:.0} digits, which is over the limit"),
                span.clone(),
            ));
        }
        Ok(())
    }

    fn unary(&self, op: Op, v: Value, span: &Range<usize>) -> Res {
        match op {
            Op::Sub => Ok(match v {
                Value::Exact(r) => Value::Exact(-r),
                Value::Approx(d) => Value::Approx(-d),
            }),
            Op::Not => Ok(Value::from(!self.int(&v, "'~'", span)?)),
            Op::Fact => self.factorial(&v, span),
            _ => unreachable!("not a unary operator: {op:?}"),
        }
    }

    fn factorial(&self, v: &Value, span: &Range<usize>) -> Res {
        let n = self.int(v, "factorial", span)?;
        if n < IBig::ZERO {
            return Err(Error::new("factorial of a negative number", span.clone()));
        }
        let n = u64::try_from(&n).unwrap_or(u64::MAX);
        let nf = n as f64;
        // Stirling: log2(n!) ~ n*log2(n) - n*log2(e)
        let bits = if n < 2 {
            0.0
        } else {
            nf * nf.log2() - nf * std::f64::consts::LOG2_E
        };
        self.too_large(bits, span)?;
        Ok(Value::from(IBig::from(
            (1..=n).map(UBig::from).product::<UBig>(),
        )))
    }

    fn binary(&self, op: Op, a: Value, b: Value, sa: &Range<usize>, sb: &Range<usize>) -> Res {
        use Value::{Approx, Exact};
        match op {
            Op::Add | Op::Sub | Op::Mul => Ok(match (&a, &b) {
                (Exact(x), Exact(y)) => Exact(match op {
                    Op::Add => x + y,
                    Op::Sub => x - y,
                    _ => x * y,
                }),
                _ => {
                    let (x, y) = (self.approx(&a), self.approx(&b));
                    let r = match op {
                        Op::Add => &x + &y,
                        Op::Sub => &x - &y,
                        _ => return Ok(Approx(&x * &y)),
                    };
                    // Cancellation (sqrt(2)**2 - 2) leaves pure rounding noise: snap it to 0.
                    let scale = mag(&x).max(mag(&y));
                    Approx(self.snap(r, scale))
                }
            }),
            Op::Div => {
                if b.is_zero() {
                    return Err(Error::new("division by zero", sb.clone()));
                }
                Ok(match (&a, &b) {
                    (Exact(x), Exact(y)) => Exact(x / y),
                    _ => Approx(self.approx(&a) / self.approx(&b)),
                })
            }
            Op::Rem => self.remainder(&a, &b, sb, false),
            Op::Pow => self.pow(&a, &b, sa, sb),
            Op::And | Op::Or | Op::Xor => {
                let sym = &format!("'{}'", op_symbol(op));
                let (x, y) = (self.int(&a, sym, sa)?, self.int(&b, sym, sb)?);
                Ok(Value::from(match op {
                    Op::And => x & y,
                    Op::Or => x | y,
                    _ => x ^ y,
                }))
            }
            Op::Shl | Op::Shr => {
                let sym = &format!("'{}'", op_symbol(op));
                let x = self.int(&a, sym, sa)?;
                let n = self.int(&b, sym, sb)?;
                if n < IBig::ZERO {
                    return Err(Error::new("shift amount can't be negative", sb.clone()));
                }
                let n = usize::try_from(&n).unwrap_or(usize::MAX);
                if op == Op::Shr {
                    // Arithmetic shift: rounds toward negative infinity, like Python.
                    return Ok(Value::from(if n >= bit_len(&x) {
                        if x < IBig::ZERO {
                            IBig::NEG_ONE
                        } else {
                            IBig::ZERO
                        }
                    } else {
                        x >> n
                    }));
                }
                self.too_large(bit_len(&x) as f64 + n as f64, sb)?;
                Ok(Value::from(x << n))
            }
            Op::Not | Op::Fact => unreachable!("not a binary operator: {op:?}"),
        }
    }

    /// `%` truncates (sign follows the dividend, like C/Rust); `mod()` floors (sign follows
    /// the divisor, like Python).
    fn remainder(&self, a: &Value, b: &Value, sb: &Range<usize>, floor: bool) -> Res {
        if b.is_zero() {
            return Err(Error::new("division by zero", sb.clone()));
        }
        Ok(match (a, b) {
            (Value::Exact(x), Value::Exact(y)) => {
                let q = x / y;
                let q = if floor { q.floor() } else { q.trunc() };
                Value::Exact(x - y * RBig::from(q))
            }
            _ => {
                let (x, y) = (self.approx(a), self.approx(b));
                let q = &x / &y;
                let q = if floor { q.floor() } else { q.trunc() };
                Value::Approx(&x - &y * q)
            }
        })
    }

    fn pow(&self, a: &Value, b: &Value, sa: &Range<usize>, sb: &Range<usize>) -> Res {
        if let Some(e) = b.to_int() {
            if a.is_zero() && e < IBig::ZERO {
                return Err(Error::new(
                    "division by zero (0 to a negative power)",
                    sb.clone(),
                ));
            }
            return match a {
                Value::Exact(x) => {
                    let bits = (bit_len(x.numerator())
                        + bit_len(&IBig::from(x.denominator().clone())))
                        as f64;
                    let e_f = i64::try_from(&e).map_or(f64::INFINITY, |e| e.unsigned_abs() as f64);
                    // 0, 1 and -1 stay small whatever the exponent.
                    if !(x.is_zero() || x.numerator().unsigned_abs() == UBig::ONE && x.is_int()) {
                        self.too_large(bits * e_f, sb)?;
                    }
                    let e = isize::try_from(&e).unwrap_or(0);
                    Ok(Value::Exact(x.pow(e)))
                }
                Value::Approx(x) => self.fp(self.ctx().powi(x.repr(), e), "**", sb),
            };
        }
        if a.is_negative() {
            return Err(Error::new(
                "negative base needs a whole-number exponent",
                sa.clone(),
            ));
        }
        if a.is_zero() {
            return Ok(Value::from(0));
        }
        let (x, y) = (self.approx(a), self.approx(b));
        self.fp(self.ctx().powf(x.repr(), y.repr(), None), "**", sb)
    }

    fn call(&self, name: &str, args: &[Expr], span: &Range<usize>) -> Res {
        let vals = args
            .iter()
            .map(|a| self.eval(a))
            .collect::<Result<Vec<_>, _>>()?;
        let arity = |n: usize| -> Result<(), Error> {
            if vals.len() == n {
                Ok(())
            } else {
                let s = if n == 1 { "" } else { "s" };
                Err(Error::new(
                    format!("{name} takes {n} argument{s}"),
                    span.clone(),
                ))
            }
        };
        let arg_span = |i: usize| args.get(i).map_or(span.clone(), |a| a.span.clone());
        let ctx = self.ctx();

        match name {
            "min" | "max" => {
                if vals.is_empty() {
                    return Err(Error::new(
                        format!("{name} needs at least one value"),
                        span.clone(),
                    ));
                }
                let pick = if name == "min" {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                };
                let mut best = vals[0].clone();
                for v in &vals[1..] {
                    if v.cmp(&best, self.prec) == pick {
                        best = v.clone();
                    }
                }
                return Ok(best);
            }
            "gcd" | "lcm" => {
                arity(2)?;
                let a = self.int(&vals[0], name, &arg_span(0))?;
                let b = self.int(&vals[1], name, &arg_span(1))?;
                let g = IBig::from((&a).gcd(&b));
                return Ok(Value::from(if name == "gcd" {
                    g
                } else if g == IBig::ZERO {
                    IBig::ZERO
                } else {
                    (a * b).abs() / g
                }));
            }
            "mod" => {
                arity(2)?;
                return self.remainder(&vals[0], &vals[1], &arg_span(1), true);
            }
            "atan2" => {
                arity(2)?;
                let (y, x) = (self.approx(&vals[0]), self.approx(&vals[1]));
                let r = match self.unit() {
                    Some(u) => ctx.atan2_unit(y.repr(), x.repr(), u, None),
                    None => ctx.atan2(y.repr(), x.repr(), None),
                };
                return self.fp(r, name, span);
            }
            "log" if vals.len() == 2 => {
                let (x, b) = (self.approx(&vals[0]), self.approx(&vals[1]));
                if x <= DBig::ZERO {
                    return Err(Error::new("log of a number ≤ 0", arg_span(0)));
                }
                if b <= DBig::ZERO || b == DBig::ONE {
                    return Err(Error::new("log base must be > 0 and ≠ 1", arg_span(1)));
                }
                let lx = ctx.ln(x.repr(), None);
                let lb = ctx.ln(b.repr(), None);
                return match (lx, lb) {
                    (Ok(lx), Ok(lb)) => Ok(Value::Approx(lx.value() / lb.value())),
                    _ => Err(Error::new("log is undefined here", span.clone())),
                };
            }
            _ => {}
        }

        if !is_function(name) {
            return Err(Error::new(
                format!("unknown function '{name}'"),
                span.clone(),
            ));
        }
        arity(1)?;
        let v = &vals[0];
        let s = arg_span(0);
        let x = self.approx(v);
        let rad_or_unit = |r: FpResult<DBig>| self.fp(r, name, &s);

        match name {
            "abs" => Ok(match v {
                Value::Exact(r) => Value::Exact(r.clone().abs()),
                Value::Approx(d) => Value::Approx(d.clone().abs()),
            }),
            "floor" | "ceil" | "round" | "trunc" => Ok(Value::from(match v {
                Value::Exact(r) => match name {
                    "floor" => r.floor(),
                    "ceil" => r.ceil(),
                    "round" => r.round(),
                    _ => r.trunc(),
                },
                Value::Approx(d) => match name {
                    "floor" => d.floor(),
                    "ceil" => d.ceil(),
                    "round" => d.round(),
                    _ => d.trunc(),
                }
                .to_int()
                .value(),
            })),
            "fact" => self.factorial(v, &s),
            "sqrt" => {
                if v.is_negative() {
                    return Err(Error::new("sqrt of a negative number", s));
                }
                if let Some(exact) = exact_root(v, 2) {
                    return Ok(exact);
                }
                self.fp(ctx.sqrt(x.repr()), name, &s)
            }
            "cbrt" => {
                if let Some(exact) = exact_root(v, 3) {
                    return Ok(exact);
                }
                self.fp(ctx.cbrt(x.repr()), name, &s)
            }
            "ln" | "log" | "log10" | "log2" => {
                if x <= DBig::ZERO {
                    return Err(Error::new(format!("{name} of a number ≤ 0"), s));
                }
                let r = match name {
                    "ln" => ctx.ln(x.repr(), None),
                    "log2" => ctx.log2(x.repr(), None),
                    _ => ctx.log10(x.repr(), None),
                };
                self.fp(r, name, &s)
            }
            "exp" => self.fp(ctx.exp(x.repr(), None), name, &s),
            "sin" | "cos" | "tan" => {
                let r = match (name, self.unit()) {
                    ("sin", Some(u)) => ctx.sin_unit(x.repr(), u, None),
                    ("cos", Some(u)) => ctx.cos_unit(x.repr(), u, None),
                    ("tan", Some(u)) => ctx.tan_unit(x.repr(), u, None),
                    ("sin", None) => ctx.sin(x.repr(), None),
                    ("cos", None) => ctx.cos(x.repr(), None),
                    _ => ctx.tan(x.repr(), None),
                };
                // sin(pi) is not exactly 0 because pi is rounded: snap that noise away.
                match rad_or_unit(r)? {
                    Value::Approx(d) => Ok(Value::Approx(self.snap(d, mag(&x).max(0)))),
                    exact => Ok(exact),
                }
            }
            "asin" | "acos" | "atan" => {
                if name != "atan" && x.clone().abs() > DBig::ONE {
                    return Err(Error::new(
                        format!("{name} needs a value between -1 and 1"),
                        s,
                    ));
                }
                let r = match (name, self.unit()) {
                    ("asin", Some(u)) => ctx.asin_unit(x.repr(), u, None),
                    ("acos", Some(u)) => ctx.acos_unit(x.repr(), u, None),
                    ("atan", Some(u)) => ctx.atan_unit(x.repr(), u, None),
                    ("asin", None) => ctx.asin(x.repr(), None),
                    ("acos", None) => ctx.acos(x.repr(), None),
                    _ => ctx.atan(x.repr(), None),
                };
                rad_or_unit(r)
            }
            "sinh" => self.fp(ctx.sinh(x.repr(), None), name, &s),
            "cosh" => self.fp(ctx.cosh(x.repr(), None), name, &s),
            "tanh" => self.fp(ctx.tanh(x.repr(), None), name, &s),
            _ => unreachable!("is_function and this match disagree on {name}"),
        }
    }

    /// Full-turn divisor for the `*_unit` trig functions, or None for radians.
    fn unit(&self) -> Option<usize> {
        match self.settings.angle {
            AngleUnit::Deg => Some(360),
            AngleUnit::Grad => Some(400),
            AngleUnit::Rad => None,
        }
    }

    /// Zero out a result that is pure rounding noise relative to the magnitude of its inputs.
    fn snap(&self, r: DBig, scale: isize) -> DBig {
        if r != DBig::ZERO && mag(&r) < scale - (self.prec - GUARD_DIGITS) as isize {
            DBig::ZERO
        } else {
            r
        }
    }
}

/// Names a variable can't take: constants, `ans`, `in` and functions. (Units are not names.)
fn is_builtin(name: &str) -> bool {
    matches!(name, "pi" | "π" | "tau" | "τ" | "e" | "ans" | "in") || is_function(name)
}

fn is_function(name: &str) -> bool {
    matches!(
        name,
        "abs"
            | "floor"
            | "ceil"
            | "round"
            | "trunc"
            | "fact"
            | "sqrt"
            | "cbrt"
            | "ln"
            | "log"
            | "log10"
            | "log2"
            | "exp"
            | "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "atan2"
            | "sinh"
            | "cosh"
            | "tanh"
            | "min"
            | "max"
            | "gcd"
            | "lcm"
            | "mod"
    )
}

/// Decimal order of magnitude: floor(log10(|x|)). Zero counts as very small.
fn mag(x: &DBig) -> isize {
    let repr = x.repr();
    if repr.significand() == &IBig::ZERO {
        return isize::MIN / 2;
    }
    repr.digits() as isize + repr.exponent() - 1
}

fn bit_len(x: &IBig) -> usize {
    x.unsigned_abs().bit_len()
}

/// sqrt/cbrt of a perfect power stays exact: sqrt(16) = 4, cbrt(-27/8) = -3/2.
fn exact_root(v: &Value, n: u32) -> Option<Value> {
    let Value::Exact(r) = v else { return None };
    let root = |x: &UBig| -> Option<UBig> {
        let s = if n == 2 { x.sqrt() } else { x.cbrt() };
        (s.pow(n as usize) == *x).then_some(s)
    };
    let num = root(&r.numerator().unsigned_abs())?;
    let den = root(r.denominator())?;
    let num = if r.numerator() < &IBig::ZERO {
        -IBig::from(num)
    } else {
        IBig::from(num)
    };
    Some(Value::Exact(RBig::from_parts(num, den)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::decimal;

    fn settings(angle: AngleUnit) -> Settings {
        Settings {
            angle,
            ..Settings::default()
        }
    }

    fn calc_with(src: &str, s: &Settings) -> String {
        match eval(src, None, s) {
            Ok(v) => decimal(&v, s.digits),
            Err(e) => panic!("{src:?} failed: {} at {:?}", e.msg, e.span),
        }
    }

    fn calc(src: &str) -> String {
        calc_with(src, &Settings::default())
    }

    /// Like `calc` but rounded to 20 digits, for irrational results.
    fn calc20(src: &str) -> String {
        let s = Settings::default();
        decimal(&eval(src, None, &s).unwrap(), 20)
    }

    fn err(src: &str) -> Error {
        eval(src, None, &Settings::default()).unwrap_err()
    }

    #[test]
    fn exact_arithmetic() {
        assert_eq!(calc("0.1 + 0.2"), "0.3");
        assert_eq!(calc("1/3*3"), "1");
        assert_eq!(calc("2 ** 100"), "1267650600228229401496703205376");
        assert_eq!(calc("2 ** -2"), "0.25");
        assert_eq!(calc("-2 ** 2"), "-4");
        assert_eq!(calc("(-2) ** 3"), "-8");
        assert_eq!(calc("10 / 4"), "2.5");
        assert!(matches!(
            eval("1/3", None, &Settings::default()),
            Ok(Value::Exact(_))
        ));
    }

    #[test]
    fn remainder_and_mod() {
        assert_eq!(calc("7 % 3"), "1");
        assert_eq!(calc("-7 % 3"), "-1", "% truncates like C/Rust");
        assert_eq!(calc("mod(-7, 3)"), "2", "mod floors like Python");
        assert_eq!(calc("5.5 % 2"), "1.5");
    }

    #[test]
    fn bitwise() {
        assert_eq!(calc("0xFF & 0x0F"), "15");
        assert_eq!(calc("0xF0 | 0x0F"), "255");
        assert_eq!(calc("6 ^ 3"), "5", "^ is XOR (D-1)");
        assert_eq!(calc("~0"), "-1");
        assert_eq!(calc("1 << 64"), "18446744073709551616");
        assert_eq!(calc("-5 >> 1"), "-3", ">> is arithmetic (floor)");
        assert_eq!(calc("-1 >> 1000"), "-1");
        assert_eq!(calc("1 >> 1000"), "0");
        assert_eq!(
            calc("-1 & 0xFF"),
            "255",
            "negatives are infinite two's complement"
        );
    }

    #[test]
    fn bitwise_matches_native_i64() {
        let samples = [0i64, 1, -1, 7, -8, 0x55AA, i64::MAX, i64::MIN, 123_456_789];
        for &a in &samples {
            for &b in &samples {
                assert_eq!(calc(&format!("({a}) & ({b})")), (a & b).to_string());
                assert_eq!(calc(&format!("({a}) | ({b})")), (a | b).to_string());
                assert_eq!(calc(&format!("({a}) ^ ({b})")), (a ^ b).to_string());
            }
            assert_eq!(calc(&format!("~({a})")), (!a).to_string());
            for n in [0u32, 1, 7, 63] {
                assert_eq!(calc(&format!("({a}) >> {n}")), (a >> n).to_string());
            }
        }
    }

    #[test]
    fn bitwise_rejects_fractions() {
        let e = err("2.5 & 1");
        assert_eq!(e.span, 0..3, "points at the bad operand");
        assert!(e.msg.contains("whole number"));
        assert!(err("1 << -1").msg.contains("negative"));
    }

    #[test]
    fn exact_roots() {
        assert_eq!(calc("sqrt(16)"), "4");
        assert_eq!(calc("sqrt(1/4)"), "0.5");
        assert_eq!(calc("cbrt(-27)"), "-3");
        assert!(matches!(
            eval("sqrt(16)", None, &Settings::default()),
            Ok(Value::Exact(_))
        ));
        assert_eq!(calc20("sqrt(2)"), "1.4142135623730950488");
        assert!(err("sqrt(-1)").msg.contains("negative"));
    }

    #[test]
    fn rounding_noise_is_hidden() {
        assert_eq!(calc_with("sin(pi)", &settings(AngleUnit::Rad)), "0");
        assert_eq!(calc_with("cos(pi/2)", &settings(AngleUnit::Rad)), "0");
        assert_eq!(calc("sqrt(2) ** 2 - 2"), "0");
        assert_eq!(calc("sqrt(2) ** 2"), "2");
        assert_eq!(calc("pi - pi"), "0");
    }

    #[test]
    fn small_results_are_not_snapped() {
        let s = settings(AngleUnit::Rad);
        // sin(x) = x - x³/6 - …, so the full result is just below 1e-30, and must not become 0.
        let v = eval("sin(1e-30)", None, &s).unwrap();
        assert_eq!(decimal(&v, 20), "1e-30");
        assert!(decimal(&v, 64).starts_with("9.999"));
        assert_eq!(calc("1e-30 + 0"), "1e-30");
    }

    #[test]
    fn degrees_are_exact() {
        assert_eq!(calc("sin(30)"), "0.5");
        assert_eq!(calc("cos(60)"), "0.5");
        assert_eq!(calc("sin(90)"), "1");
        assert_eq!(calc("cos(90)"), "0");
        assert_eq!(calc("asin(0.5)"), "30");
        assert_eq!(calc("atan2(1, 1)"), "45");
        assert_eq!(calc_with("sin(100)", &settings(AngleUnit::Grad)), "1");
    }

    #[test]
    fn radians() {
        let s = settings(AngleUnit::Rad);
        let v = eval("asin(1)", None, &s).unwrap();
        assert_eq!(decimal(&v, 20), "1.5707963267948966192");
    }

    #[test]
    fn functions() {
        assert_eq!(calc("abs(-3.5)"), "3.5");
        assert_eq!(calc("floor(-2.5)"), "-3");
        assert_eq!(calc("ceil(2.1)"), "3");
        assert_eq!(calc("trunc(-2.7)"), "-2");
        assert_eq!(calc("round(2.5)"), "3");
        assert_eq!(calc("floor(pi)"), "3");
        assert_eq!(calc("min(3, 1/2, 2)"), "0.5");
        assert_eq!(calc("max(3, pi, 2)"), calc("pi"));
        assert_eq!(calc("gcd(12, 18)"), "6");
        assert_eq!(calc("lcm(4, 6)"), "12");
        assert_eq!(calc("5!"), "120");
        assert_eq!(calc("fact(0)"), "1");
        assert_eq!(calc20("ln(e)"), "1");
        assert_eq!(calc20("log10(1000)"), "3");
        assert_eq!(calc20("log2(1024)"), "10");
        assert_eq!(calc20("log(8, 2)"), "3");
        assert_eq!(calc20("exp(1)"), calc20("e"));
        assert_eq!(calc20("2 ** 0.5"), calc20("sqrt(2)"));
        assert_eq!(calc20("pi"), "3.1415926535897932385");
    }

    #[test]
    fn domain_errors() {
        assert!(err("ln(0)").msg.contains("≤ 0"));
        assert!(err("asin(2)").msg.contains("between -1 and 1"));
        assert!(err("(-8) ** 0.5").msg.contains("negative base"));
        assert!(err("0 ** -1").msg.contains("division by zero"));
        assert!(err("(-3)!").msg.contains("negative"));
        assert!(err("2.5!").msg.contains("whole number"));
    }

    #[test]
    fn division_by_zero_points_at_divisor() {
        let e = err("1 / (2 - 2)");
        assert_eq!(e.msg, "division by zero");
        assert_eq!(e.span, 4..11);
    }

    #[test]
    fn names() {
        assert!(err("foo").msg.contains("unknown name 'foo'"));
        assert!(err("foo(1)").msg.contains("unknown function"));
        assert!(err("sqrt").msg.contains("needs (…)"));
        assert!(err("sqrt(1, 2)").msg.contains("takes 1 argument"));
        assert!(err("gcd(1)").msg.contains("takes 2 arguments"));
    }

    #[test]
    fn huge_results_are_refused_quickly() {
        assert!(err("2 ** 100000000").msg.contains("digits"));
        assert!(err("1 << 100000000").msg.contains("digits"));
        assert!(err("100000000!").msg.contains("digits"));
        assert!(err("10 ** 10 ** 10").msg.contains("digits"));
        // Trivial bases are fine at any size.
        assert_eq!(calc("1 ** 100000000000"), "1");
        assert_eq!(calc("(-1) ** 100000000001"), "-1");
        assert_eq!(calc("0 ** 100000000000"), "0");
    }

    #[test]
    fn chaining_from_ans() {
        let s = Settings::default();
        let ans = eval("5 + 3", None, &s).unwrap();
        let next = eval("* 2", Some(&ans), &s).unwrap();
        assert_eq!(decimal(&next, 10), "16");
        let next = eval("ans / 4", Some(&ans), &s).unwrap();
        assert_eq!(decimal(&next, 10), "2");
        let neg = eval("-1", Some(&ans), &s).unwrap();
        assert_eq!(
            decimal(&neg, 10),
            "-1",
            "leading '-' is a sign, not a chain"
        );
        let e = eval("* 2", None, &s).unwrap_err();
        assert_eq!(e.span, 0..1);
    }

    fn eval_env(src: &str, vars: &HashMap<String, Value>) -> Result<Outcome, Error> {
        let steps = HashMap::from([(12, Value::from(100))]);
        let ans = Value::from(7);
        let env = Env {
            ans: Some(&ans),
            vars,
            steps: &steps,
        };
        eval_in(src, &env, &Settings::default())
    }

    #[test]
    fn assignment_returns_the_value_and_name() {
        let vars = HashMap::new();
        let o = eval_env("x = 2 + 3", &vars).unwrap();
        assert_eq!(o.value, Value::from(5));
        assert_eq!(o.assign.as_deref(), Some("x"));
        let o = eval_env("Speed = * 2", &vars).unwrap();
        assert_eq!(o.value, Value::from(14), "chains from ans");
        assert_eq!(
            o.assign.as_deref(),
            Some("speed"),
            "names are case-insensitive"
        );
        assert_eq!(eval_env("2 + 3", &vars).unwrap().assign, None);
        assert_eq!(
            eval("x = 4", None, &Settings::default()),
            Ok(Value::from(4))
        );
    }

    #[test]
    fn variables_are_usable() {
        let vars = HashMap::from([("x".to_string(), Value::from(5))]);
        assert_eq!(eval_env("x * 2", &vars).unwrap().value, Value::from(10));
        assert_eq!(eval_env("X ** 2", &vars).unwrap().value, Value::from(25));
        let o = eval_env("x = x + 1", &vars).unwrap();
        assert_eq!((o.value, o.assign.as_deref()), (Value::from(6), Some("x")));
        let e = eval_env("y + 1", &vars).unwrap_err();
        assert_eq!((e.msg.as_str(), e.span), ("unknown name 'y'", 0..1));
    }

    #[test]
    fn builtin_names_cant_be_assigned() {
        let vars = HashMap::new();
        for name in ["pi", "e", "tau", "ans", "sqrt", "max", "mod"] {
            let e = eval_env(&format!("{name} = 1"), &vars).unwrap_err();
            assert!(e.msg.contains("built-in"), "{name}: {}", e.msg);
            assert_eq!(e.span, 0..name.len());
        }
        assert!(
            eval_env("PI = 3", &vars)
                .unwrap_err()
                .msg
                .contains("built-in")
        );
        assert_eq!(eval_env("pi = 1/0", &vars).unwrap_err().span, 0..2);
    }

    #[test]
    fn data_size_units() {
        assert_eq!(calc("4KiB"), "4096");
        assert_eq!(calc("1.5 GiB"), "1610612736");
        assert_eq!(calc("512MB"), "512000000");
        assert_eq!(calc("2TB"), "2000000000000");
        assert_eq!(calc("100B"), "100");
        assert_eq!(calc("1 kb"), "1000");
        assert_eq!(calc("1 PiB"), "1125899906842624");
        assert_eq!(calc("3GiB in MiB"), "3072");
        assert_eq!(calc("1536 in KiB"), "1.5", "plain numbers are bytes");
        assert_eq!(
            calc("1 GB in GiB"),
            "0.931322574615478515625",
            "stays exact"
        );
        assert_eq!(calc("1 GiB / 4 KiB"), "262144");
        assert_eq!(calc("1 GiB + 512 MiB in MiB"), "1536");
        assert_eq!(calc("2 ** 10 KiB"), "1048576");
        assert_eq!(calc("-1 KiB"), "-1024");
        assert_eq!(calc("0x10 KiB"), "16384");
        assert_eq!(calc("pi KB"), calc("pi * 1000"));
        let s = Settings::default();
        let ans = Value::from(1 << 20);
        let v = eval("in KiB", Some(&ans), &s).unwrap();
        assert_eq!(v, Value::from(1024), "'in' chains from ans");
        let vars = HashMap::new();
        let o = eval_env("x = 2 GiB in MiB", &vars).unwrap();
        assert_eq!(
            (o.value, o.assign.as_deref()),
            (Value::from(2048), Some("x"))
        );
        assert!(
            eval_env("in = 3", &vars)
                .unwrap_err()
                .msg
                .contains("built-in")
        );
    }

    #[test]
    fn step_references() {
        let vars = HashMap::new();
        assert_eq!(eval_env("#12 + 1", &vars).unwrap().value, Value::from(101));
        let e = eval_env("1 + #13", &vars).unwrap_err();
        assert_eq!((e.msg.as_str(), e.span), ("no step #13", 4..7));
        assert_eq!(step_refs("#1 + #22 * x"), vec![1, 22]);
        assert_eq!(step_refs("1 + $"), Vec::<i64>::new());
    }
}
