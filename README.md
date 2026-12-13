# Calc

A dark, keyboard-first developer calculator for Windows and Linux.

- Scientific and programmer features on one screen, with no modes
- Live results as you type, with arbitrary-precision math
- Hex / dec / oct / bin and the bits, all visible at once
- A permanent, forkable history

> Early development. See [docs/SPEC.md](docs/SPEC.md) for the full plan.

## Install

Download the latest archive from the **Releases** page:

- **Windows:** `calc-windows-x64.zip`. Unzip it and run `calc.exe`.
- **Linux:** `calc-linux-x64.tar.gz`. Extract it and run `./calc`.

It is a single portable executable with nothing else to install.

## Window

- **Ctrl+Alt+Space** shows or hides Calc from any app; Esc on an empty input hides it.
  On Linux this works on X11. Under Wayland, bind a shortcut in your desktop settings instead.
- **Ctrl+T** keeps the window on top, **Alt+C** switches to a compact input-and-result window.

## Build from source

```sh
cargo run --release
```

On Linux you need the X11/xkb development packages:
`sudo apt-get install libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev`.
