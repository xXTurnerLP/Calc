//! Smart paste (R-12): numbers the way developers copy them from code, logs and spreadsheets.

/// Rust and C integer suffixes, longest first so `u16` wins over `u`.
const INT_SUFFIXES: [&str; 19] = [
    "usize", "isize", "u128", "i128", "u16", "u32", "u64", "i16", "i32", "i64", "ull", "llu", "u8",
    "i8", "ul", "lu", "ll", "u", "l",
];
const FLOAT_SUFFIXES: [&str; 3] = ["f32", "f64", "f"];
/// Thousands separators: comma, space, no-break spaces, apostrophe (Swiss, C++14).
const SEPARATORS: [char; 6] = [',', ' ', '\u{a0}', '\u{202f}', '\u{2009}', '\''];

/// If the pasted `text` is a single, optionally signed number written in a way the lexer
/// doesn't read (`1,234,567.89`, `0xFFu32`, `FFh`, `#FF8800`), rewrite it and say what changed.
/// In an expression only thousands commas outside parentheses go (`1,234 + 1`), so
/// `max(1,234)` keeps its commas; anything else is only trimmed.
pub fn normalize_paste(text: &str) -> (String, Option<String>) {
    let text = text.trim();
    let sign_len = text
        .chars()
        .next()
        .filter(|c| matches!(c, '-' | '+' | '−'))
        .map_or(0, char::len_utf8);
    let (sign, body) = text.split_at(sign_len);
    match number(body.trim_start()) {
        Some((n, note)) => (format!("{sign}{n}"), Some(note)),
        None => match without_thousands_commas(text) {
            Some(t) => (t, Some("thousands commas removed".into())),
            None => (text.to_string(), None),
        },
    }
}

/// `text` without the commas that can only be thousands separators, or None if it has none.
/// Outside parentheses a comma means nothing else, so one is a separator when it follows a
/// group of 1 to 3 integer digits (exactly 3 after an earlier separator) and comes before
/// exactly 3 digits. Inside parentheses it separates arguments: `max(1,234)`.
fn without_thousands_commas(text: &str) -> Option<String> {
    // A lone number that `number` turned down (`1,234 567`, `$1,234.56`) is left as it is:
    // this is only for expressions, which have an operator, a bracket or a name.
    let expression = text
        .trim_start_matches(['-', '+'])
        .chars()
        .any(|c| "+-*/%&|^<>()=".contains(c) || c.is_ascii_alphabetic());
    if !expression {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut depth = 0i32;
    // Digits in the current run, whether the run follows a '.', and whether it follows a
    // separator already removed.
    let (mut run, mut in_fraction, mut grouped, mut changed) = (0, false, false, false);
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 && !in_fraction {
            let three_after = chars.len() >= i + 4
                && chars[i + 1..i + 4].iter().all(char::is_ascii_digit)
                && !chars.get(i + 4).is_some_and(char::is_ascii_digit);
            let lead_ok = if grouped {
                run == 3
            } else {
                (1..=3).contains(&run)
            };
            if three_after && lead_ok {
                grouped = true;
                changed = true;
                run = 0;
                continue;
            }
        }
        if c.is_ascii_digit() {
            run += 1;
        } else {
            in_fraction = c == '.';
            grouped = false;
            run = 0;
        }
        out.push(c);
    }
    changed.then_some(out)
}

/// The rewritten number and a note, or None if `s` isn't one or needs no change.
fn number(s: &str) -> Option<(String, String)> {
    if let Some(hex) = s.strip_prefix('#') {
        // Only colour-sized: shorter `#12` is a history step reference (R-11).
        let colour = matches!(hex.len(), 6 | 8) && is_digits(hex, 16);
        return colour.then(|| (format!("0x{hex}"), "# read as hex".into()));
    }
    if let Some(hex) = s.strip_prefix('$') {
        return is_digits(hex, 16).then(|| (format!("0x{hex}"), "$ read as hex".into()));
    }
    for (prefix, radix) in [("0x", 16), ("0b", 2), ("0o", 8)] {
        if s.get(..2).is_some_and(|p| p.eq_ignore_ascii_case(prefix)) {
            let (digits, suffix) = split_suffix(&s[2..], &INT_SUFFIXES)?;
            return is_digits(digits, radix).then(|| {
                (
                    format!("{prefix}{digits}"),
                    format!("{suffix} suffix removed"),
                )
            });
        }
    }
    // Assembler style `0FFh`. A leading letter only counts in upper case (`FFh`), so words
    // like `ah` stay words.
    if let Some(hex) = s.strip_suffix(['h', 'H'])
        && is_digits(hex, 16)
        && (hex.starts_with(|c: char| c.is_ascii_digit()) || !hex.contains(char::is_lowercase))
    {
        return Some((format!("0x{hex}"), "trailing h read as hex".into()));
    }
    decimal(s)
}

/// `1,234,567.89`, `1 234 567`, `1.5f`, `100i64`, `2.5e3f`.
fn decimal(s: &str) -> Option<(String, String)> {
    let (s, suffix) =
        match split_suffix(s, &FLOAT_SUFFIXES).or_else(|| split_suffix(s, &INT_SUFFIXES)) {
            Some((n, suffix)) => (n, Some(suffix)),
            None => (s, None),
        };
    let (mantissa, exp) = s.split_at(s.find(['e', 'E']).unwrap_or(s.len()));
    if !exp.is_empty() {
        let digits = exp[1..].strip_prefix(['+', '-']).unwrap_or(&exp[1..]);
        if !is_digits(digits, 10) {
            return None;
        }
    }
    let (int, frac) = match mantissa.split_once('.') {
        Some((int, frac)) => (int, Some(frac)),
        None => (mantissa, None),
    };
    if frac.is_some_and(|f| !f.is_empty() && !is_digits(f, 10))
        || int.is_empty() && frac.is_none_or(str::is_empty)
    {
        return None;
    }

    let mut notes = Vec::new();
    let int = match int.chars().find(|c| !c.is_ascii_digit() && *c != '_') {
        None => int.to_string(),
        Some(sep) if SEPARATORS.contains(&sep) => {
            let groups: Vec<&str> = int.split(sep).collect();
            let first_ok = (1..=3).contains(&groups[0].len());
            let rest_ok = groups[1..].iter().all(|g| g.len() == 3);
            if !first_ok || !rest_ok || !groups.iter().all(|g| is_digits(g, 10)) {
                return None;
            }
            notes.push("thousands separators removed".to_string());
            groups.concat()
        }
        Some(_) => return None,
    };
    if int.contains('_') && !is_digits(&int, 10) {
        return None;
    }
    if let Some(suffix) = suffix {
        notes.push(format!("{suffix} suffix removed"));
    }
    if notes.is_empty() {
        return None;
    }
    let frac = frac.map(|f| format!(".{f}")).unwrap_or_default();
    Some((format!("{int}{frac}{exp}"), notes.join(", ")))
}

/// Split a known type suffix off a literal: `FF_u32` -> (`FF`, `u32`).
fn split_suffix<'a>(s: &'a str, suffixes: &[&str]) -> Option<(&'a str, &'a str)> {
    let lower = s.to_ascii_lowercase();
    let suffix = suffixes
        .iter()
        .find(|suf| lower.len() > suf.len() && lower.ends_with(*suf))?;
    let (n, suffix) = s.split_at(s.len() - suffix.len());
    Some((n.strip_suffix('_').unwrap_or(n), suffix))
}

/// Non-empty digits of `radix`, with `_` allowed between them as the lexer does.
fn is_digits(s: &str, radix: u32) -> bool {
    s.starts_with(|c: char| c.is_digit(radix)) && s.chars().all(|c| c.is_digit(radix) || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Settings, decimal, eval};

    fn norm(s: &str) -> (String, Option<String>) {
        normalize_paste(s)
    }

    /// The normalised text, checked to evaluate to `expected`.
    fn value(s: &str, expected: &str) {
        let (text, _) = normalize_paste(s);
        let settings = Settings::default();
        let v =
            eval(&text, None, &settings).unwrap_or_else(|e| panic!("{s:?} -> {text:?}: {}", e.msg));
        assert_eq!(decimal(&v, 64), expected, "{s:?} -> {text:?}");
    }

    #[test]
    fn thousands_separators() {
        assert_eq!(
            norm("1,234,567.89"),
            (
                "1234567.89".into(),
                Some("thousands separators removed".into())
            )
        );
        assert_eq!(norm("1 234 567").0, "1234567");
        assert_eq!(norm("1\u{a0}234").0, "1234");
        assert_eq!(norm("1'000'000").0, "1000000");
        assert_eq!(norm("-1,000").0, "-1000");
        assert_eq!(norm("+1,000").0, "+1000", "the sign is kept as pasted");
        assert_eq!(norm("123,456e3").0, "123456e3");
    }

    #[test]
    fn bad_grouping_is_left_alone() {
        for s in [
            "1,2",
            "12,34",
            "1234,567",
            "1,234 567",
            "1,234,56",
            ",123",
            "1,",
        ] {
            assert_eq!(norm(s), (s.to_string(), None), "{s}");
        }
    }

    #[test]
    fn thousands_commas_in_expressions() {
        let removed = |s: &str, out: &str| {
            let note = Some("thousands commas removed".to_string());
            assert_eq!(norm(s), (out.to_string(), note), "{s}");
        };
        removed("1,234,567 + 1", "1234567 + 1");
        removed("1,000 * 3", "1000 * 3");
        removed("2,500.75 - 0.75", "2500.75 - 0.75");
        removed("max(1,2) + 1,000", "max(1,2) + 1000");
    }

    #[test]
    fn expressions_are_only_trimmed() {
        assert_eq!(norm("max(1,2)"), ("max(1,2)".into(), None));
        assert_eq!(norm("  1 + 2\n"), ("1 + 2".into(), None));
        assert_eq!(norm("max(1,234)"), ("max(1,234)".into(), None));
        assert_eq!(norm("x,y"), ("x,y".into(), None));
        assert_eq!(norm("1234,567 + 1"), ("1234,567 + 1".into(), None));
        assert_eq!(norm("1,2345 + 1"), ("1,2345 + 1".into(), None));
        assert_eq!(norm("x"), ("x".into(), None));
        assert_eq!(norm(""), ("".into(), None));
        assert_eq!(norm("-"), ("-".into(), None));
    }

    #[test]
    fn valid_numbers_need_no_note() {
        for s in [
            "42", "1_000", "0xFF", "0XAB", "0b1010", "1.5", ".5", "1e6", "-3", "#12",
        ] {
            assert_eq!(norm(s), (s.to_string(), None), "{s}");
        }
        assert_eq!(norm(" 42 \r\n"), ("42".into(), None));
    }

    #[test]
    fn type_suffixes() {
        assert_eq!(
            norm("0xFFu32"),
            ("0xFF".into(), Some("u32 suffix removed".into()))
        );
        assert_eq!(norm("255u8").0, "255");
        assert_eq!(norm("1.5f").0, "1.5");
        assert_eq!(norm("1.5F").0, "1.5");
        assert_eq!(norm("2.0f64").0, "2.0");
        assert_eq!(norm("100i64").0, "100");
        assert_eq!(norm("100UL").0, "100");
        assert_eq!(norm("100ull").0, "100");
        assert_eq!(norm("0xFF_u8").0, "0xFF");
        assert_eq!(norm("0XABl").0, "0xAB");
        assert_eq!(norm("0b1010u16").0, "0b1010");
        assert_eq!(norm("1usize").0, "1");
        assert_eq!(norm("2.5e3f").0, "2.5e3");
        assert_eq!(
            norm("1,000u32").1.as_deref(),
            Some("thousands separators removed, u32 suffix removed")
        );
        // `f` is a hex digit: no float suffixes on hex.
        assert_eq!(norm("0xFFf"), ("0xFFf".into(), None));
        assert_eq!(norm("0x1Gu8"), ("0x1Gu8".into(), None));
        assert_eq!(norm("u8"), ("u8".into(), None));
    }

    #[test]
    fn hex_notations() {
        assert_eq!(
            norm("FFh"),
            ("0xFF".into(), Some("trailing h read as hex".into()))
        );
        assert_eq!(norm("0FFh").0, "0x0FF");
        assert_eq!(norm("10h").0, "0x10");
        assert_eq!(norm("1ah").0, "0x1a");
        assert_eq!(norm("ah"), ("ah".into(), None), "lowercase word");
        assert_eq!(norm("h"), ("h".into(), None));
        assert_eq!(norm("#FF8800").0, "0xFF8800");
        assert_eq!(norm("#ff8800cc").0, "0xff8800cc");
        assert_eq!(
            norm("#FF8"),
            ("#FF8".into(), None),
            "short: a step reference"
        );
        assert_eq!(norm("$FF").0, "0xFF");
        assert_eq!(norm("$"), ("$".into(), None));
        assert_eq!(norm("$1,234.56"), ("$1,234.56".into(), None));
    }

    #[test]
    fn normalised_text_evaluates() {
        value("1,234,567.89", "1234567.89");
        value("1 234 567", "1234567");
        value("1_000", "1000");
        value("0xFFu32", "255");
        value("255u8", "255");
        value("1.5f", "1.5");
        value("2.0f64", "2");
        value("100i64", "100");
        value("0XAB", "171");
        value("FFh", "255");
        value("#FF8800", "16746496");
        value("$FF", "255");
        value("-0x10u8", "-16");
        value("  42\n", "42");
    }
}
