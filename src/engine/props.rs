//! Property tests (N-6): bit operations against native integers, and round trips.

use super::{Settings, Value, decimal, eval};
use proptest::prelude::*;

fn calc(src: &str, s: &Settings) -> String {
    let v = eval(src, None, s).unwrap_or_else(|e| panic!("{src}: {}", e.msg));
    decimal(&v, s.digits)
}

fn unsigned(bits: u32) -> Settings {
    Settings {
        word_bits: bits,
        signed: false,
        ..Settings::default()
    }
}

proptest! {
    /// Unbounded integers act like infinite two's complement, so i64 operands give i64
    /// answers (D-5).
    #[test]
    fn bitwise_matches_i64(a: i64, b: i64, n in 0u32..64) {
        let s = Settings::default();
        prop_assert_eq!(calc(&format!("{a} & {b}"), &s), (a & b).to_string());
        prop_assert_eq!(calc(&format!("{a} | {b}"), &s), (a | b).to_string());
        prop_assert_eq!(calc(&format!("{a} ^ {b}"), &s), (a ^ b).to_string());
        prop_assert_eq!(calc(&format!("~{a}"), &s), (!a).to_string());
        prop_assert_eq!(calc(&format!("{a} >> {n}"), &s), (a >> n).to_string());
        let shifted = i128::from(a) << n;
        prop_assert_eq!(calc(&format!("{a} << {n}"), &s), shifted.to_string());
    }

    #[test]
    fn word_functions_match_u64(x: u64, n in 0u32..64) {
        let s = unsigned(64);
        prop_assert_eq!(calc(&format!("rol({x}, {n})"), &s), x.rotate_left(n).to_string());
        prop_assert_eq!(calc(&format!("ror({x}, {n})"), &s), x.rotate_right(n).to_string());
        prop_assert_eq!(calc(&format!("bswap({x})"), &s), x.swap_bytes().to_string());
        prop_assert_eq!(calc(&format!("bitrev({x})"), &s), x.reverse_bits().to_string());
        prop_assert_eq!(calc(&format!("popcnt({x})"), &s), x.count_ones().to_string());
        prop_assert_eq!(calc(&format!("shr({x}, {n})"), &s), (x >> n).to_string());
        prop_assert_eq!(calc(&format!("shl({x}, {n})"), &s), (x << n).to_string());
        let sar = ((x as i64) >> n) as u64;
        prop_assert_eq!(calc(&format!("sar({x}, {n})"), &s), sar.to_string());
    }

    #[test]
    fn word_functions_match_u32(x: u32, n in 0u32..32) {
        let s = unsigned(32);
        prop_assert_eq!(calc(&format!("rol({x}, {n})"), &s), x.rotate_left(n).to_string());
        prop_assert_eq!(calc(&format!("bswap({x})"), &s), x.swap_bytes().to_string());
        prop_assert_eq!(calc(&format!("clz({x})"), &s), x.leading_zeros().to_string());
        prop_assert_eq!(calc(&format!("ctz({x})"), &s), x.trailing_zeros().to_string());
    }

    /// Wrap mode emulates C's fixed-width arithmetic for one operation (D-12).
    #[test]
    fn wrap_matches_native_i32(a: i32, b: i32) {
        let s = Settings { word_bits: 32, signed: true, wrap: true, ..Settings::default() };
        prop_assert_eq!(calc(&format!("{a} + {b}"), &s), a.wrapping_add(b).to_string());
        prop_assert_eq!(calc(&format!("{a} * {b}"), &s), a.wrapping_mul(b).to_string());
        prop_assert_eq!(calc(&format!("{a} - {b}"), &s), a.wrapping_sub(b).to_string());
    }

    /// Hex, octal and binary literals read back to the same integer.
    #[test]
    fn literals_round_trip(x: u64) {
        let s = Settings::default();
        prop_assert_eq!(calc(&format!("{x:#x}"), &s), x.to_string());
        prop_assert_eq!(calc(&format!("{x:#o}"), &s), x.to_string());
        prop_assert_eq!(calc(&format!("{x:#b}"), &s), x.to_string());
    }

    /// History stores values as text: storing and loading is lossless.
    #[test]
    fn storage_round_trips(n: i64, d in 1i64..1_000_000) {
        let v = eval(&format!("{n} / {d}"), None, &Settings::default()).unwrap();
        let back = Value::from_storage(&v.to_storage()).unwrap();
        prop_assert_eq!(decimal(&back, 64), decimal(&v, 64));
    }

    /// The decimal display of an exact value parses back to the same display (D-7).
    #[test]
    fn display_parses_back(n: i64, d in 1i64..10_000) {
        let s = Settings::default();
        let shown = calc(&format!("{n} / {d}"), &s);
        prop_assert_eq!(calc(&shown, &s), shown);
    }
}
