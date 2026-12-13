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
    eval.rs      AST -> Value
    value.rs     number type wrapper (arbitrary precision) + int views
    format.rs    Value -> strings (dec/hex/oct/bin, grouping)
  history.rs     SQLite store: append step, page, search, prune
  app.rs         app state + update loop (eframe::App)
  ui/            drawing only; reads/writes app state
```

- `engine` must never depend on `ui`, `egui`, or `history`. This is the one hard boundary.
- The engine's entry point is roughly `eval(input: &str, ctx: &EvalCtx) -> Result<Value, EvalError>`, where `EvalError` carries a span.
- Evaluation that may be slow runs on a worker thread. The UI shows the last good preview and a spinner. Don't add an async runtime: use a plain `std::thread` + channel.
- History is a tree: each step has an `id` and a `parent_id`. "Fork" just means the next step's parent is a different step.

## Stack (see SPEC Q-3/Q-4 for the pending decisions)

- GUI: `eframe` / `egui` (recommended, pending confirmation).
- Numbers: pure-Rust arbitrary precision, `dashu` and/or `astro-float`. Spike first and prefer one library.
- Storage: `rusqlite` with the `bundled` feature, WAL mode. One file: `%APPDATA%\Calc\history.db`.
- Paths: `directories` crate (or `std::env::var("APPDATA")` if that is all we need).
- Tests: built-in `#[test]`. Add `proptest` only for engine bit-op/round-trip properties.

## Semantics to keep consistent

- Math is unbounded by default. Word size (8/16/32/64) and signedness affect **views** and bit ops, not normal arithmetic, unless wrap mode (R-27) is on.
- `**` is power. `^` is XOR (pending SPEC Q-1: confirm before implementing the parser).
- Bitwise precedence follows Rust/Python, not C (SPEC Q-2).
- Every history step stores the eval settings it used, so replaying it gives the same result.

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
- Toolchain: stable Rust, MSVC target (`x86_64-pc-windows-msvc`), Windows-first.
