# Calc design system

A small set of rules for how Calc looks. Every colour, size and gap in `src/app` comes from the
tokens in `src/app/theme.rs`; this page explains them. Sources: Material's dark theme, Apple's
HIG (dark mode, contrast), Refactoring UI, and Atlassian / Ant Design spacing.

## Principles

1. **The data is the brightest thing on screen.** Results, base rows and history results use
   the primary text colour. Labels, hints and chrome step back. Controls (keypad, chips) never
   outshine the numbers they produce.
2. **Hierarchy comes from colour first, size second.** Three text colours do most of the work;
   there are only a handful of sizes.
3. **Group with space and surfaces, not lines.** Related things sit close together on a shared
   surface; groups are separated by a larger gap. Lines are a last resort (history rows, where
   dense, similar items need a boundary).
4. **Dark grey, not black; lighter means higher.** Elevation is shown by lighter surfaces, not
   shadows.
5. **Contrast is measured, not eyeballed.** Primary and secondary text are ≥ 7:1 on every
   surface; tertiary text is ≥ 4.5:1 on the surfaces it's used on.
6. **Accent means "active" or "the thing to do".** It marks selected toggles, the current
   history step, focus, and the `=` key. Nothing else is blue.

## Surfaces

| Token | Use |
|---|---|
| `BG_BASE` | Side panels: history, keypad. The frame around the work. |
| `BG_MAIN` | The central column. |
| `BG_CARD` | Groups inside the centre (input + result, bases + bits, float, variables); history row hover. |
| `CONTROL` / `CONTROL_HOVER` / `CONTROL_ACTIVE` | Buttons and chips. |
| `BORDER` | Hairlines: the input field, history row dividers, panel edges. |

## Text

| Token | Use |
|---|---|
| `TEXT` | Data: the result, base values, history results, variable values. |
| `TEXT_2` | Content that supports the data: history expressions, button labels, secondary readings. |
| `TEXT_3` | Labels and metadata: `HEX`, step numbers, hints, section titles. |
| `ACCENT` | Active state and the primary action. |
| `ERROR` / `WARN` | Errors and "doesn't fit" notes. |

## Type scale

| Token | Size | Use |
|---|---|---|
| `CAPTION` | 11 | Step numbers. |
| `SMALL` | 12 | Row labels (`HEX`), hints, secondary readings, chips. |
| `BODY` | 13 | UI text, expressions. |
| `VALUE` | 15 | Values: base rows, history results, float rows. |
| `INPUT` | 18 | The expression line, and the unit after the result. |
| `RESULT` | 30 | The live result. |

Numbers are always monospace, so digits line up and don't jump as they change.

## Spacing

A 4 px grid. `XS` 4, `S` 8, `M` 12.

- Inside a group (label to value, row to row): `XS`–`S`.
- Card padding: `M`. Between cards: `M`.
- Panel margins: `M`.

## Components

- **Layout:** history and keypad are side panels on `BG_BASE`; the centre is a column of
  cards on `BG_MAIN`, at most 640 px wide and centred, so labels stay near their values on a
  wide window.
- **Card:** `BG_CARD`, radius 8, padding `M`.
- **Rows with a label** (base and float rows): the label sits in a fixed column and the value
  wraps in its own column beside it, so a wrapped BIN row lines up under its first digits.
  Hover fills the row with `CONTROL` and shows a pointing hand: the row is a button (copy).
- **Chip** (toggles in headers): `CONTROL` fill, `TEXT_2` label; selected = accent-tinted fill
  with `ACCENT` label.
- **Hover and press:** anything clickable shows a pointing hand. Buttons and chips step up to
  `CONTROL_ACTIVE` with a `TEXT` label on hover; pressed or keyboard-focused ones also get a
  1 px `ACCENT` ring.
- **History row:** expression in `TEXT_2` (`BODY`), result right-aligned in `TEXT` (`VALUE`),
  step number in `TEXT_3`. One-pixel `BORDER` divider between rows; hover fills `BG_CARD`; the
  current step gets an accent bar on the left.
- **Keypad:** digits on `CONTROL` with `TEXT` labels; operators, functions and editing keys on
  the quieter `BG_CARD` (operators with `ACCENT` labels, the rest `TEXT_2`). `=` is the only
  accent-filled key.
