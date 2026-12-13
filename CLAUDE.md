# Calc

A dark, keyboard-first **developer calculator** for Windows, in Rust. Scientific and programmer features share one screen (no modes). It shows live results, all bases and the bits at once, and keeps a permanent, forkable history.

**The full requirements are in [docs/SPEC.md](docs/SPEC.md)**: requirement IDs `R-xx`, priorities, and open questions. Read it before working on a feature.

## Priorities (in order)

1. **UX.** The calculator works *for* the user. Keyboard first, never lose input, live feedback, no modes, no surprises.
2. **Simplicity of code and architecture.** Build up, don't build down. It is far cheaper to add structure when it is needed than to remove it later.
3. **Performance.** Instant start, no input lag, 0% CPU at idle.

## Simplicity rules (non-negotiable)

- **One crate** until it is clearly painful. Modules, not a workspace.
- **No abstraction before the second real use.** No traits with a single implementation, no "manager"/"service" layers, no plugin systems, no generic config frameworks.
- **Few dependencies.** Every new crate needs a reason. Prefer the standard library. Don't add a crate for something that takes ~50 lines.
- **Plain data plus functions.** Enums and structs, and `match` over dynamic dispatch.
- **Small vertical slices.** Each change should be a working feature, not scaffolding for later.
- **Delete freely.** Dead code, speculative options, and commented-out blocks go.
- No comments that restate the code. Comment the *why* and non-obvious numeric semantics.

## Architecture

A single binary crate:

```
src/
  main.rs        startup: load state, create window
  engine/        pure, UI-free, fully unit-tested
    lexer.rs     text -> tokens (with spans for error highlighting)
    parser.rs    tokens -> AST (Pratt parser)
    eval.rs      AST -> Value; FUNCTIONS lists every function
    paste.rs     smart paste: pasted numbers (1,234 / 0xFFu32 / FFh) -> input text
    value.rs     number type wrapper (arbitrary precision) + int views
    format.rs    Value -> decimal display string
    word.rs      fixed-width integer views (word size, signedness) + digit grouping
    time.rs      unix timestamp -> UTC date/time (R-14)
    float.rs     IEEE-754 views: value as f32/f64, integer bits read as a float
  history.rs     SQLite store: append step, page, prune, key/value state
  app/
    mod.rs       App state + actions (commit, fork, recall…); eframe::App lays out panels
    input.rs     expression line, live result, toast
    history_panel.rs  virtualised history list, row actions, prune dialog
    programmer.rs     bases, word size/signedness/wrap, bit grid, float rows
    keypad.rs    button grid that edits the input at its cursor
    vars_panel.rs     variables list: click to type a name, copy, delete
    palette.rs   Ctrl+K command palette: Command enum, fuzzy filter, run
    undo.rs      undo/redo stack for the input, coalescing typing into steps
    theme.rs     design tokens (colours, type scale, spacing) and the egui style; see docs/DESIGN.md
    widgets.rs   small shared drawing helpers
    window.rs    always on top, compact mode, global show/hide hotkey
```

- `engine` must never depend on `ui`, `egui`, or `history`. This is the one hard boundary.
- The engine's entry point is roughly `eval(input: &str, ctx: &EvalCtx) -> Result<Value, EvalError>`, where `EvalError` carries a span.
- Evaluation that may be slow runs on a worker thread. The UI shows the last good preview and a spinner. Don't add an async runtime: use a plain `std::thread` + channel.
- History is a tree: each step has an `id` and a `parent_id`. "Fork" just means the next step's parent is a different step.

## Stack (decided, see SPEC section 8)

- GUI: `eframe` / `egui`, using the glow backend for fast startup.
- Numbers: `dashu` only (`IBig`, `RBig`, `DBig`). Keep values exact (int/rational) when possible and use `DBig` for irrational results. Compute with guard digits, then round for display.
- Storage: `rusqlite` with the `bundled` feature, WAL mode, one file `history.db` in the platform data dir.
- Tests: built-in `#[test]`. Add `proptest` only for engine bit-op/round-trip properties.

## Platforms & CI

- **Windows first, Linux supported.** No platform-specific code outside small `#[cfg]` blocks at the edges (paths, tray, hotkey). Release builds on Windows hide the console (`windows_subsystem = "windows"`).
- `.github/workflows/ci.yml`: fmt + clippy + test on `windows-latest` and `ubuntu-latest` for every push/PR. Keep it green.
- `.github/workflows/release.yml`: pushing tag `vX.Y.Z` builds release binaries and attaches `calc-windows-x64.zip` and `calc-linux-x64.tar.gz` to a GitHub Release. Bump `version` in `Cargo.toml` before tagging.

## Semantics to keep consistent

- Math is unbounded by default. Word size (8/16/32/64) and signedness affect **views** and bit ops, not normal arithmetic, unless wrap mode (R-27) is on.
- `**` is power. `^` is XOR (D-1).
- Precedence: unary → `**` → `* / %` → `+ -` → `<< >>` → `&` → `^` → `|` (D-2).
- Every history step stores the eval settings it used, so replaying it gives the same result.

## Data

- `history.db` lives in `%APPDATA%\Calc` (Windows) or `~/.local/share/calc` (Linux).
- **Set `CALC_DATA_DIR` to use another folder.** Always do this when running the app for testing, so the user's real history stays clean.
- The schema is versioned with `PRAGMA user_version` in `History::init`. Add a migration step there and never edit an old one.

## Commands

```powershell
cargo run                     # debug run
cargo run --release           # check real performance here
cargo test                    # all tests
cargo clippy --all-targets -- -D warnings
cargo fmt
```

Before you call any change done, `cargo fmt`, `cargo clippy` (no warnings) and `cargo test` must pass.

## Working conventions

- Reference requirement IDs in commit messages (`R-22: bit grid drag-select`).
- New engine behaviour comes with tests in the same change. Cover edge cases: overflow, negatives in unsigned views, non-integers in bit ops, and empty or partial input.
- UI changes: run the app and look at it. Check keyboard-only use and a narrow window.
- When a requirement is ambiguous, update `docs/SPEC.md` (or ask). Don't invent behaviour silently.
- Toolchain: stable Rust. MSVC on Windows (`x86_64-pc-windows-msvc`), GNU on Linux.
- **Commit regularly**, one logical change per commit with a clear message, so history stays clean and readable. Don't leave large uncommitted piles of work.
