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
| R-03 | P0 | **Chaining.** If a step starts with a binary operator (`* 2`, `<< 4`, `!`), it applies to the previous result (`ans`). This makes keypad-style "5 + 3 = × 2 =" work naturally, and every step is recorded. A leading `-` is always a negative sign, never "ans minus", so typing `-5` works; use `ans - 5` to subtract. (The keypad's − button on empty input can insert `ans-`.) |
| R-04 | P0 | **Arbitrary precision.** Integers are unbounded. Decimals use exact or high-precision arithmetic, so `0.1 + 0.2 = 0.3` and `1/3*3 = 1`. Precision for irrational results is configurable (default 64 significant digits shown, more on demand). |
| R-05 | P0 | **Mixed-base literals:** `0x1F`, `0b1010`, `0o17`, `42`, `1e6`, and `1_000_000` (underscore separators). |
| R-06 | P0 | **Operators:** `+ - * / % **` (power), unary `-`, bitwise `& | ^ ~ << >>`, and parentheses. Implicit multiplication (`2pi`, `3(4+1)`) is out of scope (user decision for 1.0): `2pi` stays an error that says an operator is missing. `^` is XOR (D-1). |
| R-07 | P0 | **Functions:** `sqrt cbrt abs floor ceil round trunc`, `sin cos tan asin acos atan atan2`, `sinh cosh tanh`, `ln log10 log2 log(x, base) exp`, `n!` / `fact`, `min max`, `gcd lcm`, `mod`. Constants: `pi e tau`. |
| R-08 | P0 | **Angle unit** (deg/rad/grad) is shown as a toggle in the input bar and cycled with one key. It is saved with each history step. |
| R-09 | P0 | **Errors are inline and non-destructive.** The bad token is highlighted with a short message, and input is never cleared. While the expression is incomplete (`5 + `), the last valid preview stays dimmed. |
| R-10 | P0 | **Expensive computations never freeze the UI.** Evaluation runs off the UI thread and can be cancelled. Results that would be huge (e.g. `2**10000000`) show a size estimate and need confirmation. |
| R-11 | P1 | **Variables:** `x = 5`, then use `x`. `ans` = last result. `#12` = the result of history step 12. |
| R-12 | P1 | **Smart paste.** Accepts `1,234,567.89`, `1 234 567`, `0xFFu32`, `255u8`, `1.5f`, `0XAB`, and a trailing `h` (`FFh`). Thousands separators and C suffixes are stripped. The user sees what was normalised. |
| R-13 | P1 | **Data-size units:** `4KiB`, `1.5 GiB`, `512MB`, plus conversion with `in` (`3GiB in MiB`). |
| R-14 | P2 | Unix timestamp → date/time, and `#RRGGBB` colour preview/split. Date → timestamp input is out of scope (user decision for 1.0). |
| R-15 | P1 | **Show the interpretation** of ambiguous-precedence expressions, with implicit parentheses, in the preview (see D-2). |
| R-16 | P1 | **Multi-line paste.** Pasting several lines runs each one as a step, in order. |
| R-17 | P0 | **Results are never clipped.** Long results shrink to fit the width down to a readable size, then wrap. Huge results (>1000 chars) show the start plus the digit count; copying always gives the full value. An exact non-terminating fraction also shows the fraction itself (`= 1/3`). |

## 3. Programmer panel (always visible when there's room)

| ID | Pri | Requirement |
|----|-----|-------------|
| R-20 | P0 | **All representations at once:** HEX, DEC, OCT, BIN, each grouped (nibbles/bytes/thousands; grouping is configurable). Right-click a row for the grouping menu, or use the palette's *Cycle hex/bin grouping* and *Cycle decimal separator*; the choice is saved (D-19). |
| R-21 | P0 | **Word size** 8/16/32/64 and **signed/unsigned** toggles. DEC shows *both* the signed and unsigned interpretations. |
| R-22 | P0 | **Bit grid:** 64 clickable bits, grouped by nibble and byte, with bit indices visible. Clicking a bit toggles it, and dragging across bits sets or clears a range. |
| R-23 | P0 | **Click a representation row to copy it**, with a toast. Shortcut keys copy hex/dec/oct/bin directly. |
| R-24 | P0 | **Out-of-range values are explained, not hidden.** When the value is non-integer, negative in unsigned mode, or wider than the word size, the panel shows the wrapped/truncated view with a clear badge (e.g. "truncated to 32 bits", "fraction dropped"). |
| R-25 | P1 | **Editable rows.** Typing in the HEX (or any other) row updates everything else. Double-click a row (or *Edit hex row* etc. in the palette) to turn it into a text field holding its digits, all selected; every valid edit replaces the input with the matching literal, so the result, the other rows and the bit grid follow live. Enter, Tab or a click elsewhere keeps it, Esc puts the previous input back (D-18). |
| R-26 | P1 | **Bit operations:** `rol ror sar shr shl popcnt clz ctz bswap bitrev`, `nand nor xnor`, `align_up(x, n)`, `align_down`, `next_pow2`, `bits(x, hi, lo)` for field extraction. |
| R-27 | P1 | **Wrap mode toggle.** Off (default) = unbounded math. On = every result is masked to the word size with C-like semantics, for emulating `u32` arithmetic. The current state is always visible. |
| R-28 | P1 | **IEEE-754 inspector:** shows f32/f64 sign, exponent and mantissa for the current value, and reinterprets hex as a float (`0x3F800000` → `1.0`). |
| ~~R-29~~ | — | *Dropped (user decision for 1.0):* byte view (ASCII rendering, opposite endianness). `bswap()` covers endianness. |

## 4. History (forever, forkable)

| ID | Pri | Requirement |
|----|-----|-------------|
| R-40 | P0 | **Every committed step is stored permanently**, along with its expression, result, timestamp, parent step, and the settings that affect evaluation (angle unit, word size, wrap mode, precision). |
| R-41 | P0 | **Persistence.** History survives restarts and crashes, because each write is committed immediately. |
| R-42 | P0 | **Fork from anywhere.** Selecting a step either *continues from its result* (the next step's parent is that step) or *loads its expression for editing*. History is a tree, and branches are shown with a light indent/graph marker. |
| R-43 | P0 | **Chains are readable.** A chained step also shows its full expression (`(5+3)*2`), so a chain can be copied as one formula. |
| R-44 | P0 | **Scales to 1M+ entries.** The list is virtualised and loaded in pages, with no slowdown as history grows. |
| R-45 | P0 | **Pruning is manual or opt-in, never automatic by default.** Options: delete older than X days, keep the last N, or delete a selection. Pinned steps are never pruned. The current database size is shown. **Selection:** Ctrl+click toggles a row, Shift+click selects the rows from the last Ctrl+clicked one (by position in the list as shown, so it works on search results); neither continues from the step. Plain click and double-click keep their meaning and leave the selection alone. Selected rows are highlighted and the header shows "N selected · Delete… · Clear". Delete… (or "Delete N selected…" in a selected row's context menu) asks "Delete N steps? This can't be undone." and says how many pinned steps are kept; pinned steps are skipped. Deleting is one transaction; children of deleted steps lose their parent link. Esc clears the selection, and so does changing the search text or deleting anything. The selection is by step id, so it survives reloads and new commits. |
| R-46 | P1 | **Search** history (expression, result, note) with Ctrl+F. |
| R-47 | P1 | **Pin/star** steps and **attach a note** to any step. |
| R-48 | P1 | **Shell-style recall.** With the input empty, Up/Down walks recent expressions. |
| R-49 | P2 | Export history (CSV/JSON). |

## 5. Window & app behaviour

| ID | Pri | Requirement |
|----|-----|-------------|
| R-60 | P0 | **Dark theme**, modern and dense but not cramped, with a monospace font for numbers and expressions. Light theme is P2. |
| R-61 | P0 | **Restore state** on start: window size and position, panel layout, toggles, and the unfinished input line. The window's normal size, outer position and maximized state are saved as they change, but not while minimized, while maximized (size and position keep the normal geometry to return to), in compact mode or during a compact switch. A saved position is used only if it is sane (both coordinates within −10000…20000 points; negatives are other monitors). Once the window exists, before it is shown, it is checked against the connected monitors: if less than half of it, or not enough of its top edge to grab, is on a monitor (e.g. that monitor was unplugged), it moves the shortest distance onto the monitor it overlaps most, else the primary. Leaving compact mode restores the normal size but not maximized. |
| R-62 | P0 | **Responsive layout:** wide = input/result + programmer panel + keypad + history side by side; narrow = panels collapse into a stack or drawer. Rules: history is a left side panel when the window is ≥ 720 px wide (shown per the saved Ctrl+H choice); narrower, it hides, and Ctrl+H opens it as a bottom panel for that session only. The keypad is a fixed right side panel when the centre keeps ≥ 360 px next to it, otherwise it goes below the programmer panel. Everything stays usable at the 360×240 minimum (vertical scroll). |
| R-63 | P0 | **Keypad.** Mouse-usable buttons cover digits, operators, scientific functions, and bit operations, each with a shortcut tooltip. Buttons edit the input line at its cursor (never a mode); function keys insert `name(` and wrap a selection; = commits like Enter. Shown/hidden with Alt+K. |
| R-64 | P1 | **Command palette** (Ctrl+K) with fuzzy search over every function, setting, and action. Lists every action (with its shortcut, if any), every function (inserts `name(` at the cursor, wrapping a selection, like the keypad) and the constants pi, e, tau. Matching is a case-insensitive subsequence of the name, ranking prefixes, then contiguous matches, then word starts (`ts` finds Toggle signed); a description containing the query matches last (`root` finds sqrt). Up/Down select, Enter or a click runs and closes, Esc or a click outside closes; the expression input keeps its text and cursor. |
| R-65 | P1 | **Always-on-top toggle** and **compact mode** (input + result only). Always on top: Ctrl+T or the ⊤ header button, saved across restarts. Compact mode: Alt+C or the ⊟ header button, saved across restarts; it shows the header row, input and result only and shrinks the window to 440×170 (resizable, min 300×110, size not saved). Leaving it restores the normal window size, which compact mode never overwrites. All shortcuts still work in compact mode; Ctrl+H and Alt+K (and their header buttons) leave compact mode instead of toggling a panel that isn't shown. |
| R-66 | P1 | **Global hotkey** to show or hide the window from anywhere: **Win+Alt+C** (D-17). It brings the window to the front, or hides it if it's already in front. Esc on empty input hides the window. No tray icon (user decision for 1.0, D-17). Linux: works on X11; under Wayland, global hotkeys need the desktop's own shortcut settings, so we document that. |
| R-67 | P1 | **Undo/redo** for input edits (Ctrl+Z / Ctrl+Y or Ctrl+Shift+Z), including programmatic ones (keypad, history clicks, recall, bit grid, paste, commit). Typing groups into one step per word (a new step at an operator, space or paren, a switch between typing and deleting, or a pause over 1 s); every other change is a step of its own. Ctrl+Z right after Enter brings the committed expression back into the input (the step stays in history). Session only, 200 steps. |
| ~~R-68~~ | — | *Dropped (user decision for 1.0):* settings UI and light theme. Grouping style is set from the programmer panel (R-20). |

## 6. Default keyboard map (draft)

| Key | Action |
|-----|--------|
| Enter | Commit step |
| Esc | Clear the history selection if there is one; else clear input; if already empty, hide the window (only when the global hotkey is registered, so it can come back) |
| Win+Alt+C (global) | Show / hide the window from any app |
| Up / Down (empty input) | Recall history |
| Ctrl+C (no selection) | Copy result |
| Ctrl+Shift+H / D / O / B | Copy as hex / dec / oct / bin |
| Alt+1 / 2 / 3 / 4 | Word size 8 / 16 / 32 / 64 |
| Alt+S | Toggle signed/unsigned |
| Alt+A | Cycle angle unit |
| Ctrl+H | Show/hide history |
| Alt+K | Show/hide keypad |
| Ctrl+K | Command palette (Up/Down, Enter runs, Esc closes) |
| Ctrl+F | Search history (opens the panel). In the search box, Enter returns to the input and keeps the filter, Esc clears it |
| Ctrl+T | Always on top |
| Alt+C | Compact mode |
| Ctrl+Z / Ctrl+Y (or Ctrl+Shift+Z) | Undo / redo input edits; Ctrl+Z after Enter brings the committed expression back |

## 7. Non-functional

| ID | Requirement |
|----|-------------|
| N-1 | Cold start to accepting input in **< 300 ms** on a normal machine. Target: < 150 ms. |
| N-2 | Keystroke to updated preview in **< 16 ms** for typical expressions. |
| N-3 | **0% CPU when idle**: repaint only on input, animation, or a finished computation. |
| N-4 | **Windows and Linux.** Windows is the primary target; Linux must build, run, and pass CI. Each platform ships as a single portable executable with no runtime installs. Data lives in the platform data dir: `%APPDATA%\Calc\` on Windows, `~/.local/share/calc/` on Linux. |
| N-7 | **CI/CD on GitHub Actions.** Every push runs fmt, clippy and tests on Windows and Linux. Pushing a `v*` tag builds release binaries and attaches them to a GitHub Release (Windows `.zip`, Linux `.tar.gz`). An installer (MSI, AppImage/.deb) is P2. |
| N-5 | A history database can't be corrupted by a crash mid-write (SQLite WAL). |
| N-6 | Every engine behaviour is covered by unit tests. Bit operations are also checked against native `u64`/`i64` with property tests. |

## 8. Decisions

- **D-1 — `^` is XOR**, as in C, Rust and Python, so pasted code just works. `**` is power, and the keypad's xʸ button inserts `**`.
- **D-2 — Operator precedence follows C/Rust/Python, highest first:**
  unary `- ~` → `**` (right-assoc) → `* / %` → `+ -` → `<< >>` → `&` → `^` → `|`.
  C, Rust and Python all agree on this order. They only disagree once comparison operators (`==`, `<`) are involved, and we don't have those. One known surprise in all of them: shifts and bitwise ops bind *looser* than `+`, so `x & 0xFF + 1` means `x & 0x100` and `1 << 2 + 1` is `8`.
  UX answer (R-15): when an expression mixes operators whose relative precedence people misread, a dim line under the input shows how it was read, with the implied parentheses written out: `reads as  x & (0xFF + 1)`. Parentheses are added where a parent and child operator come from different *families* (arithmetic `+ - * / % **`, shifts `<< >>`, `&`, `^`, `|`), so `1 + 2 << 3` → `(1 + 2) << 3` and `a | b & c` → `a | (b & c)`; for `-2 ** 2` → `-(2 ** 2)` (also `~`); and for chained `**`: `2 ** 3 ** 2` → `2 ** (3 ** 2)`. Arithmetic among itself (`1 + 2 * 3`, `8 / 2 * 4`), same-level chains (`a << b >> c`) and units (`2 ** 10 KiB`) show nothing. Literals keep the user's spelling and the user's own parentheses are kept; call arguments are shown as typed. Nothing is shown while the input has an error.
- **D-3 — Numbers: `dashu` only** (pure Rust, MIT/Apache).
  - A spike confirmed it covers everything: unbounded `IBig`, exact `RBig` (`1/3*3 = 1`), and decimal-base `DBig` (`0.1+0.2 = 0.3` exactly).
  - It has sqrt/ln/log/exp/powf and full trig, including exact degree trig via `sin_unit(360)` (`sin 30° = 0.5`).
  - Speed: typical ops take tens of µs, `1000!` takes 0.1 ms, and `2**1000000` takes 38 ms.
  - Rules: values stay exact (integer/rational) whenever possible and fall back to `DBig` for irrational results. We compute with guard digits and round the display, so `sin(pi)` shows `0`, not `4e-70`.
  - Some dashu functions panic on infinite input: guard them in `eval`.
- **D-4 — GUI: `eframe`/`egui`.** It suits a custom interactive UI (bit grid, history tree, live preview), gives full control over the dark look, is plain Rust, and runs on Windows and Linux.
- **D-5 — `%` vs `mod`.** `%` truncates, so the sign follows the dividend, as in C/Rust (`-7 % 3 = -1`). `mod(a, b)` floors, so the sign follows the divisor, as in Python (`mod(-7, 3) = 2`). `>>` is an arithmetic shift (floor), and negative integers behave as infinite two's complement (`-1 & 0xFF = 255`).
- **D-6 — Default angle unit is degrees**, the same as the Windows calculator. Degree and grad trig is exact at special angles (`sin 30 = 0.5`).
- **D-7 — Number display.** Exact integers are shown in full. Everything else is rounded to `digits` significant digits (default 64), with plain notation for 1e-6 ≤ |x| < 1e21 and `1.5e-9` style outside that. The output always parses back as valid input.
- **D-8 — Variables and step references (R-11).** `name = expr` assigns; the step's result is the assigned value and it's recorded in history like any step. Names are case-insensitive (like all identifiers) and can't be a constant (`pi e tau`), `ans`, or a function name. Reassigning is allowed. Variables are app state (saved across restarts), not part of history, so re-running an old step that uses `x` uses the current `x`. `#12` is the result of history step 12 (the dim `#id` in each history row); a pruned step gives "no step #12". The right side of an assignment can chain (`x = * 2`). While the input assigns, the live result reads `x = 5` (the `x =` dim), so it's clear what Enter will store. Variables are managed in the **variables panel**, a collapsible section at the bottom of the centre column (below the programmer panel, and below the keypad when it sits there): every variable as `name = value`, sorted by name, the value truncated with the full value on hover. Clicking a row types the name at the input cursor (like a keypad key); each row has *copy* (the full value) and `×` (delete), also on right-click; *Clear all…* asks first. Deleting is UI-only, there's no `unset` syntax. With no variables, the section is a single dim hint line. Its open/collapsed state is saved.
- **D-9 — Data-size units (R-13).** `B`, decimal `KB MB GB TB PB` (powers of 1000) and binary `KiB MiB GiB TiB PiB` (powers of 1024). A unit after a value means bytes, so `4KiB` is `4096`, and `x in MiB` divides bytes by the unit: `3GiB in MiB` = `3072`, `1536 in KiB` = `1.5` (exact). The result is a plain number: `ans`, the programmer panel and Ctrl+C all see `3072`. The unit is only a label: the result line shows `3072 MiB` with the unit dim and smaller, and the history row's result text is `3072 MiB` too (so a history row's *Copy result* includes it). Only a final `in` labels the result, including after an assignment (`x = 2 GiB in MiB` shows `2048 MiB`); `4 KiB` alone has no label, because it's just bytes. Unit names ignore case (`kb`, `kB` and `KB` are all 1000 bytes, `gib` is GiB) except the lone byte, which must be a capital `B`. There are **no bit units**: `b`/`Kb`/`Mbit` would collide with bytes in a case-insensitive world and `0b…` is binary, so `8b` is an error that says so. A unit binds tighter than `* /` but looser than `**`: `1 GiB / 4 KiB` = `262144` (pages), `2**10 KiB` = 1 MiB. `in` applies to the whole expression (`1 GiB + 512 MiB in MiB` = `1536`), and a leading `in MiB` converts `ans`. Unit names and `in` can't be variable names.
- **D-10 — Smart paste (R-12, R-16).** A paste is rewritten only when the *whole* pasted text is one number, optionally signed; anything else is just trimmed, so `max(1,2)` keeps its commas. Rewrites, each reported in a toast: thousands separators `,` / space / no-break space / `'` are removed when the grouping is valid (1–3 digits, then groups of 3; `1,2` is left alone, and there's no `1.234,56` European form); Rust/C integer suffixes (`u8`…`u128`, `i8`…`i128`, `usize`, `isize`, `u l ul ull ll`) and float suffixes (`f f32 f64`, decimal only since `f` is a hex digit) are removed; `0FFh` / `FFh` is hex (a leading letter only counts in upper case, so `ah` stays a word); `$FF` is hex (so `$100` is 256, not dollars); `#RRGGBB` / `#RRGGBBAA` (exactly 6 or 8 hex digits) is hex, while shorter `#12` stays a step reference (D-8). `0XAB` and `1_000` already parse, so they pass through. Pasting several non-empty lines into an **empty** input runs each line (normalised) as a step, in order, and stops at the first line that fails, leaving it in the input; with text already in the input, a multi-line paste is refused with a toast rather than overwriting it.
- **D-11 — Bit functions (R-26).** Arguments must be whole numbers.
  - *Word functions* use the panel's word size, and read negatives as two's complement within it: `rol ror sar shr shl bswap bitrev` return the resulting word **read with the panel's signedness**, like the word itself is shown: at 8 bits `bitrev(1)` is `-128` signed and `128` unsigned (same bits, `0x80`). Returning the unsigned word in signed mode used to flag a plain result as "doesn't fit". `popcnt clz ctz` return counts, and `clz(0) = ctz(0) =` the word size. A negative rotate count rotates the other way.
  - *Word shifts work like x86 `SAR SHR SHL` on a register of the word size* (shift count ≥ 0, otherwise an error). `sar(x, n)` reads x as a **signed** word and copies the sign bit in: at 8 bits `sar(0x80, 1) = 0xC0`, `sar(0x7F, 1) = 0x3F`, `sar(-128, 7) = 0xFF`. `shr` reads x as an unsigned word and fills with zeros (`shr(0x80, 1) = 0x40`). `shl` drops the bits shifted out of the word (`shl(0x81, 1) = 2`). A count ≥ the word size gives 0, or all ones for `sar` of a negative word. Unlike x86, the count is not masked to 5/6 bits. The operators `<< >>` stay unbounded (D-5).
  - *The rest are unbounded*, like `~ & | >>`: `nand nor xnor` are `~(a & b)` etc. (`nand(0, 0) = -1`), `bits(x, hi, lo)` extracts bits `hi..=lo` of the infinite two's complement form (`bits(-1, 7, 4) = 15`), `align_up/align_down(x, n)` need `n` to be a power of two > 0 and round toward ±infinity (`align_down(-5, 4) = -8`), and `next_pow2(x)` is the smallest power of two ≥ x (`next_pow2(0) = 1`; negative is an error).
- **D-12 — Wrap mode (R-27) wraps only the final result.** When the result is an integer, it is cut to the word size and read back with the current signedness (`127 + 1 = -128` at 8 bits signed). Intermediate results stay unbounded, so `0xFFFFFFFF * 2 / 2` at 32 bits unsigned is `0xFFFFFFFF`, where C's `u32` gives `0x7FFFFFFF`. Non-integer results are left alone. Changing word size, signedness or wrap re-evaluates the input.
- **D-13 — IEEE-754 inspector (R-28).** *Value as float* rounds the exact value to the nearest f64/f32 (ties to even) and says whether that was exact, rounded (including underflow to 0) or overflowed to ±inf. *Bits as float* reads the integer's low 64 bits as an f64 and its low 32 bits as an f32, whatever the word size; a fraction is dropped and negatives are two's complement, as in the bit grid. The decimal shown is the shortest text that reads back as the same float; hovering shows sign, exponent and mantissa fields plus every digit of the exact stored value. Clicking a row copies the hex bits (value mode) or the decimal (bits mode). `-0` can't be typed, but `0x8000000000000000` as bits shows it.
- **D-14 — Timestamp and colour hints (R-14)** are dim lines under the base rows of the programmer panel, shown only when they apply, so ordinary numbers stay quiet. *Timestamp:* a whole value in 1e9..4e9 is read as unix seconds (2001..2096), in 1e12..4e12 as milliseconds, and shown as UTC (`≈ 2026-12-13 07:41:00 UTC (seconds)`); there is no time-zone conversion and no date → timestamp input yet. *Colour:* when the input (or, with an empty input, the current step's expression) is a lone `0x`/`#` literal of exactly 6 or 8 hex digits, a swatch and `R 255  G 136  B 0` (plus `A` for 8 digits, read as `RRGGBBAA`) are shown.
- **D-15 — History search (R-46).** The search box filters the list to steps whose expression, full expression, result or note contains the text, ignoring case (ASCII only, SQLite `LIKE`; `%` and `_` are literal). The scan runs on its own thread and connection, so typing never waits on it (about a quarter second per million steps); the list keeps the old matches until the new ones arrive. While filtering, branch markers are hidden (neighbouring rows aren't neighbours in the tree). Up/Down recall (R-48) ignores the filter and walks all steps.
- **D-16 — Export (R-49).** "Export…" in the history header writes every step (not just search matches) as CSV or JSON to `Documents` (else the home folder, else the data dir) as `calc-history-YYYYMMDD-HHMMSS.csv|json`, UTC, and a toast shows the path. No file dialog, to avoid a dependency. Fields: `id, parent, created` (ISO-8601 UTC), `expr, full_expr, result, note, pinned, angle, word_bits, signed, wrap`. CSV follows RFC 4180 with a header row and an empty field for no parent; JSON is an array with one object per line.
- **D-17 — Global hotkey, no tray (R-66).** The hotkey is **Win+Alt+C** (chosen by the user), fixed for now. Ctrl+Alt+*letter* is out because Windows sends AltGr as Ctrl+Alt, so it would steal characters like `ć` or `€` on many layouts; Ctrl+Alt+Space is held by the Claude desktop app; Alt+Space is the window menu and PowerToys Run. If it can't be registered, a toast says so at startup. It uses the `global-hotkey` crate (tauri project; on Windows a hidden message window with `RegisterHotKey`, on X11 a key grab via pure-Rust `x11rb`, so no new system libraries). If the hotkey can't be registered (another app or a second Calc holds it, or the session is Wayland), the app works as before and Esc on empty input only clears, so the window can never be hidden with no way back. A hidden window leaves the taskbar; closing the window still quits. **No tray icon:** `tray-icon` needs GTK 3 and libappindicator on Linux (new build and runtime dependencies, plus a GTK main loop next to winit's), and its menu crate adds weight on Windows too; the hotkey covers the main use. Revisit if users lose the hidden window. Known costs: on X11 the crate checks for key events every 50 ms on its own thread (tiny but not strictly 0% CPU); on Windows, eframe throttles repaints of a hidden window, so showing it can take up to ~100 ms.
- **D-18 — Editing a base row (R-25).** A single click on a row copies it (R-23), as before; a double-click edits it. The double-click's first click has already copied, so the clipboard changes too, but its toast is dropped so the edit isn't announced as a copy. Keyboard path: the palette's *Edit hex/dec/oct/bin row*. The field starts with the row's digits without prefix or grouping (HEX/OCT/BIN without leading zeros; DEC signed or unsigned per the toggle), all selected so typing replaces them. It accepts that base's digits, `_` and space as separators, a pasted `0x`/`0o`/`0b` prefix of the same base, and for DEC `,` separators and a leading `-`. Anything else turns the text red with a note and leaves the input at its last valid value. Each valid edit sets the input to a literal: DEC as typed; HEX/OCT/BIN digits that fit the word are bits, so in signed mode a set top bit gives a negative literal like the bit grid does (`FF` at 8-bit signed becomes `-0x1`); digits wider than the word are kept as typed (`0x1FF`) and the panel's "doesn't fit" note explains the view. Empty text is 0. Enter, Tab or clicking elsewhere ends editing and the whole edit is one undo step; Esc restores the input from before editing. While a row is being edited, Enter/Esc/Ctrl+Z/Up/Down belong to that field, not to the expression input.
- **D-19 — Digit grouping (R-20).** HEX/BIN: *4 digits* (default; `FFFF 0000`, `1111 0000`), *bytes* (`FF 00`, `11110000`: two hex digits or eight bits per group) or *none*. OCT is grouped in threes unless HEX/BIN grouping is *none*. DEC separator: `,` (default), `_`, space or none, every three digits. Grouping only changes what the rows show: copying a row or Ctrl+Shift+H/D/O/B still gives a plain literal (`0xFF00`), and an edited row (R-25) starts without separators. The setting is app state (`grouping`), saved across restarts, and not part of history steps since it doesn't change results. Set from the row right-click menu (which also has *Edit* and *Copy*) or the palette.
