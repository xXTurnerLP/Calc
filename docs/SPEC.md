# Calc — Requirements Spec

A dark, keyboard-first developer calculator for Windows, written in Rust.
Scientific and programmer features live on **one screen**: there are no modes to switch.
The calculator should work **for** you, not against you.

Requirement IDs (`R-xx`) are stable. Reference them in commits and TODOs.
Priority: **P0** = MVP, **P1** = right after MVP, **P2** = backlog.

---

## 1. Core principles

1. **One screen, no modes.** Scientific functions and programmer views appear together. A wide window shows everything; a narrow window collapses panels, and the panels are still never "modes".
2. **Type, don't click.** Everything works from the keyboard. Buttons exist for discoverability and mouse users, and each one shows its shortcut on hover.
3. **Never lose the user's work.** Never clear input on an error, never drop history, and always restore state after a restart.
4. **Live feedback.** The result updates as you type. Pressing Enter only *commits* to history.
5. **Instant.** Fast startup, no input lag, and zero CPU at idle.
6. **Simple to build.** Start minimal and add features on purpose (see CLAUDE.md).

---

## 2. Input & evaluation

| ID | Pri | Requirement |
|----|-----|-------------|
| R-01 | P0 | **Expression input line.** The user types a full expression (`(0xFF << 4) + 12`, `sqrt(2)*pi`). The result previews live on every keystroke. |
| R-02 | P0 | **Enter commits** the expression and its result to history as one *step*. Input is then ready for the next step. |
| R-03 | P0 | **Chaining.** If a step starts with a binary operator (`* 2`), it applies to the previous result (`ans`). This makes keypad-style "5 + 3 = × 2 =" work naturally, and every step is recorded. |
| R-04 | P0 | **Arbitrary precision.** Integers are unbounded. Decimals use exact or high-precision arithmetic, so `0.1 + 0.2 = 0.3` and `1/3*3 = 1`. Precision for irrational results is configurable (default 64 significant digits shown, more on demand). |
| R-05 | P0 | **Mixed-base literals:** `0x1F`, `0b1010`, `0o17`, `42`, `1e6`, and `1_000_000` (underscore separators). |
| R-06 | P0 | **Operators:** `+ - * / % **` (power), unary `-`, bitwise `& | ^ ~ << >>`, and parentheses. Implicit multiplication (`2pi`, `3(4+1)`) is P1. See open question Q-1 for what `^` means. |
| R-07 | P0 | **Functions:** `sqrt cbrt abs floor ceil round trunc`, `sin cos tan asin acos atan atan2`, `sinh cosh tanh`, `ln log10 log2 log(x, base) exp`, `n!` / `fact`, `min max`, `gcd lcm`, `mod`. Constants: `pi e tau`. |
| R-08 | P0 | **Angle unit** (deg/rad/grad) is shown as a toggle in the input bar and cycled with one key. It is saved with each history step. |
| R-09 | P0 | **Errors are inline and non-destructive.** The bad token is highlighted with a short message, and input is never cleared. While the expression is incomplete (`5 + `), the last valid preview stays dimmed. |
| R-10 | P0 | **Expensive computations never freeze the UI.** Evaluation runs off the UI thread and can be cancelled. Results that would be huge (e.g. `2**10000000`) show a size estimate and need confirmation. |
| R-11 | P1 | **Variables:** `x = 5`, then use `x`. `ans` = last result. `#12` = the result of history step 12. |
| R-12 | P1 | **Smart paste.** Accepts `1,234,567.89`, `1 234 567`, `0xFFu32`, `255u8`, `1.5f`, `0XAB`, and a trailing `h` (`FFh`). Thousands separators and C suffixes are stripped. The user sees what was normalised. |
| R-13 | P1 | **Data-size units:** `4KiB`, `1.5 GiB`, `512MB`, plus conversion with `in` (`3GiB in MiB`). |
| R-14 | P2 | Unix timestamp ↔ date/time, and `#RRGGBB` colour preview/split. |

## 3. Programmer panel (always visible when there's room)

| ID | Pri | Requirement |
|----|-----|-------------|
| R-20 | P0 | **All representations at once:** HEX, DEC, OCT, BIN, each grouped (nibbles/bytes/thousands; grouping is configurable). |
| R-21 | P0 | **Word size** 8/16/32/64 and **signed/unsigned** toggles. DEC shows *both* the signed and unsigned interpretations. |
| R-22 | P0 | **Bit grid:** 64 clickable bits, grouped by nibble and byte, with bit indices visible. Clicking a bit toggles it, and dragging across bits sets or clears a range. |
| R-23 | P0 | **Click a representation row to copy it**, with a toast. Shortcut keys copy hex/dec/oct/bin directly. |
| R-24 | P0 | **Out-of-range values are explained, not hidden.** When the value is non-integer, negative in unsigned mode, or wider than the word size, the panel shows the wrapped/truncated view with a clear badge (e.g. "truncated to 32 bits", "fraction dropped"). |
| R-25 | P1 | **Editable rows.** Typing in the HEX (or any other) row updates everything else. |
| R-26 | P1 | **Bit operations:** `rol ror sar popcnt clz ctz bswap bitrev`, `nand nor xnor`, `align_up(x, n)`, `align_down`, `next_pow2`, `bits(x, hi, lo)` for field extraction. |
| R-27 | P1 | **Wrap mode toggle.** Off (default) = unbounded math. On = every result is masked to the word size with C-like semantics, for emulating `u32` arithmetic. The current state is always visible. |
| R-28 | P1 | **IEEE-754 inspector:** shows f32/f64 sign, exponent and mantissa for the current value, and reinterprets hex as a float (`0x3F800000` → `1.0`). |
| R-29 | P2 | Byte view: ASCII/char rendering, plus the value in the opposite endianness. |

## 4. History (forever, forkable)

| ID | Pri | Requirement |
|----|-----|-------------|
| R-40 | P0 | **Every committed step is stored permanently**, along with its expression, result, timestamp, parent step, and the settings that affect evaluation (angle unit, word size, wrap mode, precision). |
| R-41 | P0 | **Persistence.** History survives restarts and crashes, because each write is committed immediately. |
| R-42 | P0 | **Fork from anywhere.** Selecting a step either *continues from its result* (the next step's parent is that step) or *loads its expression for editing*. History is a tree, and branches are shown with a light indent/graph marker. |
| R-43 | P0 | **Chains are readable.** A chained step also shows its full expression (`(5+3)*2`), so a chain can be copied as one formula. |
| R-44 | P0 | **Scales to 1M+ entries.** The list is virtualised and loaded in pages, with no slowdown as history grows. |
| R-45 | P0 | **Pruning is manual or opt-in, never automatic by default.** Options: delete older than X days, keep the last N, or delete a selection. Pinned steps are never pruned. The current database size is shown. |
| R-46 | P1 | **Search** history (expression, result, note) with Ctrl+F. |
| R-47 | P1 | **Pin/star** steps and **attach a note** to any step. |
| R-48 | P1 | **Shell-style recall.** With the input empty, Up/Down walks recent expressions. |
| R-49 | P2 | Export history (CSV/JSON). |

## 5. Window & app behaviour

| ID | Pri | Requirement |
|----|-----|-------------|
| R-60 | P0 | **Dark theme**, modern and dense but not cramped, with a monospace font for numbers and expressions. Light theme is P2. |
| R-61 | P0 | **Restore state** on start: window size and position, panel layout, toggles, and the unfinished input line. |
| R-62 | P0 | **Responsive layout:** wide = input/result + programmer panel + keypad + history side by side; narrow = panels collapse into a stack or drawer. |
| R-63 | P0 | **Keypad.** Mouse-usable buttons cover digits, operators, scientific functions, and bit operations, each with a shortcut tooltip. |
| R-64 | P1 | **Command palette** (Ctrl+K) with fuzzy search over every function, setting, and action. |
| R-65 | P1 | **Always-on-top toggle** and **compact mode** (input + result only). |
| R-66 | P1 | **Global hotkey** to show or hide the window from anywhere. App stays in the tray. Esc on empty input hides the window. |
| R-67 | P1 | **Undo/redo** for input edits (Ctrl+Z / Ctrl+Y). |
| R-68 | P2 | Settings UI for themes, fonts, and grouping style. |

## 6. Default keyboard map (draft)

| Key | Action |
|-----|--------|
| Enter | Commit step |
| Esc | Clear input; if already empty, hide the window (when the tray is enabled) |
| Up / Down (empty input) | Recall history |
| Ctrl+C (no selection) | Copy result |
| Ctrl+Shift+H / D / O / B | Copy as hex / dec / oct / bin |
| Alt+1 / 2 / 3 / 4 | Word size 8 / 16 / 32 / 64 |
| Alt+S | Toggle signed/unsigned |
| Alt+A | Cycle angle unit |
| Ctrl+K | Command palette |
| Ctrl+F | Search history |
| Ctrl+T | Always on top |
| Ctrl+Z / Ctrl+Y | Undo / redo |

## 7. Non-functional

| ID | Requirement |
|----|-------------|
| N-1 | Cold start to accepting input in **< 300 ms** on a normal machine. Target: < 150 ms. |
| N-2 | Keystroke to updated preview in **< 16 ms** for typical expressions. |
| N-3 | **0% CPU when idle**: repaint only on input, animation, or a finished computation. |
| N-4 | Single portable `.exe` with no runtime installs. Data lives in `%APPDATA%\Calc\`. |
| N-5 | A history database can't be corrupted by a crash mid-write (SQLite WAL). |
| N-6 | Every engine behaviour is covered by unit tests. Bit operations are also checked against native `u64`/`i64` with property tests. |

## 8. Open questions (decide before or during implementation)

- **Q-1 — What does `^` mean?** XOR (C/Rust/Python, so pasted code just works) or power (school/scientific)?
  *Recommendation:* `^` = XOR and `**` = power, with the keypad's xʸ button inserting `**`. This could become a setting later.
- **Q-2 — Operator precedence for bitwise vs comparison.** *Recommendation:* use Rust/Python precedence, where `&` binds tighter than `==`. C's ordering is a known footgun.
- **Q-3 — Number library.** It must give unbounded integers, exact decimals/rationals, and transcendental functions at configurable precision, in pure Rust (GMP/`rug` is painful on Windows MSVC). Candidates: `dashu` (int + decimal float + ratio) and `astro-float` (strong on trig/exp/ln). *Plan:* a small spike first. Prefer **one** library and add the second only if the first can't do trig.
- **Q-4 — GUI toolkit.** *Recommendation:* `eframe`/`egui`. It suits a custom interactive UI like the bit grid, history tree and live preview, gives full control over a dark look, is fast to iterate on, and keeps everything in plain Rust. The main alternative is `iced` (more polished defaults, but custom widgets cost more).
