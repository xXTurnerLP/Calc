<p align="center">
  <img src="docs/icon.png" width="96" alt="Calc icon">
</p>

<h1 align="center">Calc</h1>

<p align="center">
  <b>A dark, keyboard-first developer calculator for Windows and Linux.</b><br>
  Type an expression and see the result, every base and every bit as you type. Exact math with
  no size limit, and a history that keeps everything.
</p>

<p align="center">
  <a href="https://github.com/xXTurnerLP/Calc/releases"><b>Download</b></a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#what-you-can-type">What you can type</a> ·
  <a href="#essential-shortcuts">Shortcuts</a> ·
  <a href="#building-from-source">Build from source</a>
</p>

<p align="center">
  <a href="https://github.com/xXTurnerLP/Calc/releases/latest"><img src="https://img.shields.io/github/v/release/xXTurnerLP/Calc" alt="Latest release"></a>
  <a href="https://github.com/xXTurnerLP/Calc/actions/workflows/ci.yml"><img src="https://github.com/xXTurnerLP/Calc/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>

![Calc with an expression and its live result, the value in hex, decimal, octal and binary, the 32-bit grid, the float readings and a history of earlier steps](docs/screenshot.png)

<sub>The input shows how it was read (`((0xC0FFEE * 3) >> 4) | 1`) and its result live. Below it are
every base, a clickable **bit grid** for a 32-bit word, and the value as an `f64` and `f32`. The
**history** on the left keeps every step: steps typed in hex show hex results, and a click
continues from any of them.</sub>

## Why Calc

- **One screen, no modes.** Scientific and programmer features sit side by side. There is no
  "programmer mode" to switch into, and nothing to switch back.
- **Exact, unbounded math.** `0.1 + 0.2` is `0.3`, `1/3*3` is `1`, and `2**4096` is written out
  in full. Irrational results like `pi` are computed to 16–1000 significant digits.
- **Every base and every bit at once.** Hex, decimal, octal and binary for an 8/16/32/64-bit
  word, signed or unsigned. Click a bit to flip it, or double-click a row to type in that base.
- **A history that keeps everything.** Every step is saved permanently. You can search, pin,
  annotate and prune it, and fork from any step: click it to continue from its result,
  double-click to edit it.
- **Never in the way.** Results appear as you type, and your unfinished input survives a restart.
  `Win+Alt+C` shows or hides Calc from any app. A compact, always-on-top mode is one key away.
- **Pastes what you copy.** `1,234,567`, `0x7fff_ffffu32`, `FFh` and `#FF8800` are cleaned up on
  paste. Several pasted lines run as separate steps.

## Download

Grab the latest version from the **[Releases page](https://github.com/xXTurnerLP/Calc/releases)**.
Calc is a single portable executable with nothing to install:

| Platform | File | How to run |
|---|---|---|
| Windows 10 / 11 (x64) | `calc-windows-x64.zip` | Unzip anywhere and run `calc.exe` |
| Linux (x86_64) | `calc-linux-x64.tar.gz` | Unpack and run `./calc` |

The Windows build isn't code-signed yet, so SmartScreen may warn on first start: choose
*More info → Run anyway*.

## Quick start

1. **Type an expression:** `0xFF << 4`, `sqrt(2)`, `1.5 GiB in MiB`. The result updates as
   you type, and errors point at the exact spot.
2. **Press Enter** to save it as a step. Start the next line with an operator (`* 2`, `>> 8`) to
   continue from the last result, or name it: `mtu = 1500`.
3. **Read it in any base:** the rows and the bit grid follow the result. `Alt+1`…`Alt+4` set the
   word size and `Alt+S` toggles signed. Click a row to copy it.
4. **Go back in time:** `Up` recalls earlier expressions, `Ctrl+F` searches the history, and a
   click on any step continues from it.
5. **Everything else:** `Ctrl+K` opens the command palette with every function, constant and
   action, searchable.

## A closer look

![The compact window showing pi to 1000 significant digits in a scrollable view, with Copy all](docs/compact.png)

<sub>**Compact mode** (`Alt+C`) keeps only the input and the result, small enough to keep on top
of your editor (`Ctrl+T`). Here the precision chip is at 1000 digits and *show all* opens every
digit of `pi` in a scrollable, selectable view. `Ctrl+C` always copies the full value.</sub>

## What you can type

| | |
|---|---|
| Numbers | `42`, `0xFF`, `0b1010`, `0o17`, `1e6`, `1_000_000` |
| Operators | `+ - * / %`, `**` (power), `!`, `& \| ^ ~ << >>` (`^` is XOR) |
| Functions | `sqrt sin log(x, base) gcd …` and bit functions `rol ror popcnt bswap bits(x, hi, lo) align_up …` |
| Chaining | Start with an operator to continue from the last result: `* 2`, `<< 4` |
| Variables | `x = 5`, then `x * 2`. `ans` is the last result and `#12` the result of step 12 |
| Data sizes | `1.5 GiB`, `512MB`, `3GiB in MiB` |
| Hints | Values that look like unix timestamps show their date; `#RRGGBB` shows the colour |

Word size and signedness change the *views* and bit operations, not ordinary arithmetic, so
`200 + 100` is `300` even in 8 bits. Turn on **wrap** to make arithmetic overflow like a fixed-
width integer.

## Essential shortcuts

| Keys | Action |
|---|---|
| `Enter` | Save the step |
| `Esc` | Clear the input; on an empty input, hide the window |
| `Up` / `Down` | Recall earlier expressions (on an empty input) |
| `Ctrl+C` | Copy the result (when nothing is selected) |
| `Ctrl+Shift+H` / `D` / `O` / `B` | Copy as hex / dec / oct / bin |
| `Alt+1` … `Alt+4` | Word size 8 / 16 / 32 / 64 |
| `Alt+S` / `Alt+A` | Signed or unsigned / angle unit |
| `Ctrl+K` | Command palette |
| `Ctrl+F` | Search the history |
| `Ctrl+H` / `Alt+K` | Show or hide the history / keypad |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo input edits |
| `Ctrl+T` / `Alt+C` | Always on top / compact window |
| `Win+Alt+C` | Show or hide Calc from any app |

On Linux the global hotkey works on X11. Under Wayland, bind a shortcut in your desktop
settings instead.

## Where Calc keeps its data

The history, variables and settings are in one SQLite file, `history.db`, in `%APPDATA%\Calc` on
Windows and `~/.local/share/calc` on Linux. Set `CALC_DATA_DIR` to use another folder, for example
for a portable setup. *Export* in the history panel writes every step as CSV or JSON.

## Building from source

You need stable Rust ([rustup.rs](https://rustup.rs)). Everything else, SQLite included, is
built by Cargo.

```
cargo run --release
cargo test
```

On Linux, install the X11 and xkb development packages first (Debian / Ubuntu):

```
sudo apt-get install libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev
```

CI builds and tests every push on Windows and Linux.

## Contributing

Bug reports and ideas are welcome in the issue tracker. Calc is one Rust crate: `src/engine` is
the UI-free, fully tested math (lexer, parser, evaluation, formatting), `src/history.rs` the
SQLite store and `src/app` the egui interface. [`docs/SPEC.md`](docs/SPEC.md) has the
requirements and design decisions, [`docs/DESIGN.md`](docs/DESIGN.md) the visual design system,
and [`CLAUDE.md`](CLAUDE.md) the contributor notes and conventions.

## License

Calc is released under the [MIT License](LICENSE). It embeds the Inter and JetBrains Mono fonts
(SIL Open Font License) and is built on egui, dashu, rusqlite and SQLite; their notices are in
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md), which ships with every download.
