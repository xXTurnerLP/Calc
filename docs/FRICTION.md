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

### Open

1. **Repeating decimals fill the row.** `(1.23 - 1.05) / 1.05 * 100` shows
   `17.142857142857142857…` in history. For everyday work about 15 significant digits is
   plenty. The exact value is still there through "show all" (R-17).
2. **Hints show on unrelated values.** `0x3F800000` (a float pattern) also shows a 2003 date and
   an RGB swatch. Showing a hint only when it is likely (dates in a recent range, colours only
   for 6 or 8 hex digit literals) would cut the noise.
3. **History shows hex work in decimal.** `base = 0x4000_0000` lists `1073741824`. A step whose
   input uses hex literals could show its result in hex too.
4. **Thousands separators break pasted expressions.** Smart paste rewrites a lone `1,234,567`,
   but not `1,234,567 + 1`. A comma there is ambiguous with function arguments (`max(1,234)`),
   so this needs a rule before code.
5. **The f64 row wraps** onto a second line in "value" mode at the default width when the
   decimal reading is long.
