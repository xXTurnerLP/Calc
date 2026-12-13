# Calc

A dark, keyboard-first developer calculator for Windows and Linux.

![Calc: an expression with its live result, every base, the bit grid and the history](docs/screenshot.png)

- **One screen, no modes.** Scientific and programmer features side by side.
- **Live results** as you type, with exact arbitrary-precision math: `0.1 + 0.2` is `0.3`,
  integers have no size limit.
- **Every base at once:** hex, dec, oct and bin, plus a clickable bit grid, for an 8/16/32/64-bit
  word, signed or unsigned. Double-click a row to type in that base.
- **A permanent history** you can search, pin, annotate, prune and fork from: click a step to
  continue from its result, double-click to edit it.

## Install

Download the latest archive from the **Releases** page:

- **Windows:** `calc-windows-x64.zip`. Unzip it and run `calc.exe`. The exe isn't code-signed
  yet, so Windows SmartScreen may warn on first start: choose *More info → Run anyway*.
- **Linux:** `calc-linux-x64.tar.gz`. Extract it and run `./calc`.

It is a single portable executable with nothing else to install. History is kept in
`%APPDATA%\Calc` (Windows) or `~/.local/share/calc` (Linux); set `CALC_DATA_DIR` to use
another folder.

## What you can type

| | |
|---|---|
| Numbers | `42`, `0xFF`, `0b1010`, `0o17`, `1e6`, `1_000_000` |
| Operators | `+ - * / %`, `**` (power), `!`, `& \| ^ ~ << >>` (`^` is XOR) |
| Functions | `sqrt sin log(x, base) gcd …`, bit functions `rol ror popcnt bswap bits(x, hi, lo) …` |
| Chaining | Start with an operator to continue from the last result: `* 2`, `<< 4` |
| Variables | `x = 5`, then `x * 2`; `ans` is the last result, `#12` the result of step 12 |
| Data sizes | `1.5 GiB`, `512MB`, `3GiB in MiB` |
| Paste | `1,234,567`, `0xFFu32`, `FFh`: pasted numbers are cleaned up; several lines run as steps |

Ctrl+K opens a command palette that lists every function, constant and action.

## Keyboard

| Key | Action |
|-----|--------|
| Enter | Commit the step |
| Esc | Clear the input; on an empty input, hide the window |
| Up / Down | On an empty input: recall earlier expressions |
| Ctrl+C | Copy the result (when nothing is selected) |
| Ctrl+Shift+H / D / O / B | Copy as hex / dec / oct / bin |
| Alt+1 / 2 / 3 / 4 | Word size 8 / 16 / 32 / 64 |
| Alt+S | Signed / unsigned |
| Alt+A | Angle unit (deg / rad / grad) |
| Ctrl+K | Command palette |
| Ctrl+F | Search history |
| Ctrl+H / Alt+K | Show or hide the history / keypad |
| Ctrl+Z / Ctrl+Y | Undo / redo input edits |
| Ctrl+T | Keep the window on top |
| Alt+C | Compact window: input and result only |
| **Win+Alt+C** | Show or hide Calc from any app |

On Linux the global hotkey works on X11. Under Wayland, bind a shortcut in your desktop
settings instead.

## Build from source

```sh
cargo run --release
```

On Linux you need the X11/xkb development packages:
`sudo apt-get install libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev`.

[docs/SPEC.md](docs/SPEC.md) has the full requirements and design decisions.

## License

[MIT](LICENSE)
