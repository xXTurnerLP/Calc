# Friction log

Notes from using Calc for real developer tasks, so problems are found before users hit them.
Each entry says what happened and what would fix it. Strike or delete an entry when it is done.

## 2026-12-13: first pass (fresh history, 1.1.0)

Tasks tried: extracting bit fields (`(0xDEADBEEF >> 8) & 0xFF`, `bits(…)`), setting flags,
two's complement in 8/16/32 bits, alignment (`align_up`), page counts and sizes with units,
unix timestamps in seconds and milliseconds, reading float bit patterns, percent change,
chaining onto the last result, variables for a base address, smart paste of C literals, copy as
hex, recall with Up, history search, the command palette, and typos (bad digit, unclosed
paren, division by zero, `sqrt(-4)`).

Worked well: all of the above computed correctly, with clear error messages and spans, and
unfinished input survived a restart.

### Fixed

- **The palette lost the first letter typed after Ctrl+K.** It went into the expression input
  instead, which then showed "unknown name 'h'". Keys typed in the same frame as Ctrl+K now go
  to the palette.

- **Repeating decimals filled history rows.** Rows now show 15 significant digits and "…";
  continuing from a step or copying it still uses every digit.
- **Hints showed on unrelated values.** No date for values typed in hex, octal or binary; an
  8-digit colour needs `#` (`0x3F800000` is no longer a swatch).
- **History showed hex work in decimal.** Steps with hex literals show non-negative integer
  results in hex (`0x4000_0000`).
- **Thousands commas broke pasted expressions.** `1,234,567 + 1` now pastes as `1234567 + 1`;
  commas inside parentheses stay, so `max(1,234)` is unchanged.
- **The f64 row wrapped.** Float rows stay on one line; a long decimal is cut short, with the
  full value on hover.

## 2026-12-13: found while fixing

- **No way to get more digits of `pi`** (reported by the user). Added a precision chip
  (16 … 1000 digits) and *show all* for rounded results, not just huge integers.
- **Show all stretched the input card** over the whole column. Its right-aligned row took all
  the height below it; it was rare while only huge integers showed the link.
- **Copy all fell off a compact window.** The digits view now leaves room for its controls.
