# NIRU Layout

A live layout picker for the NIRUX X11 desktop: every NIRUWM layout as a mini
diagram of the workspace you are on.

**Status: beta** · Part of the [NIRUX](https://github.com/nirucon/nirux) suite · [MIT License](LICENSE)

![NIRU Layout](docs/screenshots/main.png)

## About

NIRU Layout (`nirulayout`) shows every layout NIRUWM offers as a card with a
small diagram drawn with the windows that are really on the focused workspace:
three windows in Tile look like three windows in Tile. Pick one with the keys
or a click, change the master area, and set the column width of the Scroll
layout. The diagrams follow the desktop while the window is open.

It owns no layout state. The list comes from `niructl layouts --json`, every
change goes through `niructl layout ...`, and `niructl subscribe` tells it
what changed, so the picker, the keys and the bar never disagree.

## Features

- Every layout in NIRUWM's order, with its label, key and description; the
  layout in use is marked "in use".
- Diagrams with the real number of windows on the workspace (at least 1, at
  most 8), the master ratio and master count, and the Scroll layout's column
  width (columns past the edge are counted, `+2 >`).
- `Enter` uses the selected layout and closes; `Space` or a click uses it and
  keeps the window open to compare.
- Master area narrower or wider (`-`/`+`), one window fewer or more in it
  (`d`/`i`), and the Scroll column width 1/3, 1/2, 2/3 or full (`1` to `4`).
- Live: layout, workspace and window events update the window while it is
  open, with no polling.
- A small floating window centred on the screen with the focus; a second start
  closes it, so the same key opens and closes it.
- Theme colours, font and HiDPI scale from the shared NIRU theme (NIRUKIT),
  the suite's key standard (`?` and `F1` show every key, `Esc` closes).
- Starts in a few milliseconds: the layout list of the last start is cached
  and refreshed in the background.

## Requirements

- X11 and NIRUWM with the phase 9 `niructl` commands (NIRUX 0.15.0 or later).
  With an older NIRUWM the window explains that the layout list is missing.

## Installation

### With NIRUX

NIRUX installs NIRU Layout with the suite; `Super+Alt+L`, the "Layouts" row of
NIRU Actions and the application menu open it.

### Standalone

```sh
cargo build --release --locked
./install.sh            # ~/.local/bin, the menu entry and the icon
```

## Usage

```text
nirulayout              open the picker (a second start closes it)
nirulayout --list       name, label, key and description, tab-separated
nirulayout --list --json
```

| Keys | Action |
|---|---|
| Arrows, `h` `j` `k` `l`, `Tab` | Select a layout |
| `Home`, `End` | The first or last layout |
| `Enter` | Use the layout on this workspace and close |
| `Space`, click | Use the layout and keep the window open |
| `-`, `+` | Narrower or wider master area |
| `d`, `i` | One window fewer or more in the master area |
| `1` `2` `3` `4`, `w` | Scroll column width 1/3, 1/2, 2/3, full; the next one |
| `?`, `F1` | Show the keys |
| `Esc` | Close the help, then the window |
| `Ctrl+Q`, `Ctrl+W` | Quit |

`+` and `-` are keys of their own on the Swedish layout; `=` works for `+` on
a US keyboard.

## Configuration

None of its own: the layouts, their keys and descriptions come from NIRUWM,
the colours and font from the NIRU theme.

| Variable | Effect |
|---|---|
| `NIRULAYOUT_NIRUCTL` | Another `niructl` (the tests use a stand-in) |
| `NIRULAYOUT_TIMING=1` | Print the time to the first frame |
| `NIRULAYOUT_MULTI=1` | Do not close a running window, open another |

## Files and paths

- `~/.cache/nirulayout/layouts.json`: the layout list of the last start, so
  the first frame needs no child process. Safe to delete.

## Uninstall

NIRU Layout is removed with the suite by `nirux uninstall`. A standalone copy:
delete `~/.local/bin/nirulayout`,
`~/.local/share/applications/nirulayout.desktop`,
`~/.local/share/icons/hicolor/256x256/apps/nirulayout.png` and
`~/.cache/nirulayout`.

## Building from source

```sh
cargo build --release --locked
cargo test --locked
sh tests/cli-smoke.sh target/release/nirulayout
cargo test --locked --release --test xvfb -- --ignored   # needs Xvfb, xdotool, xprop, xwd
tests/real-niruwm.sh ../niruwm/target/release 955       # against a real NIRUWM build
```

`tests/real-niruwm.sh` runs a real NIRUWM (with its own HOME, configuration and
a PATH holding only `niructl`) in a private Xvfb with a few xterms, and checks
placement, `--list`, layout, ratio and master changes, live updates from
outside, Enter, the second start and that no `niructl subscribe` is left
behind.

The unit tests check the diagram geometry of every layout for every window
count, master count and ratio (inside the screen, tiled layouts covering it
without overlap, neighbours meeting in pixels). The Xvfb tests drive the window
against `tests/niructl-fixture.sh`, a stand-in `niructl` that speaks the same
JSON and records every command; they publish fake NIRUWM screens and windows on
the root window of a private Xvfb and never touch a real display. Set
`NLY_DISPLAY` to choose the first display number and `NLY_NIRUCTL` to run them
against a real `niructl`. CI also builds and tests with Rust 1.85, the declared
`rust-version`. The window is built on
[NIRUKIT](https://github.com/nirucon/nirukit), the toolkit the NIRUX GUI apps
share.

## Status, disclaimer and how it's made

**Status: beta.** New in NIRUX 0.15.0.

NIRUX and every niru* project are made by me, Nicklas Rudolfsson
([@nirucon](https://github.com/nirucon)), for me. They are tailored to my own
needs, preferences and workflows, on my own machines. If they fit yours too,
that's a nice bonus.

- **Free and open source.** Anyone is free to use, study, change and share
  it under the [MIT License](LICENSE).
- **No guarantees.** There is no warranty of any kind. Use it at your own
  risk, read what you install and keep backups of anything that matters.
- **How it's made.** Some of these projects I built from scratch by hand. In
  more recent releases I have used Claude, Anthropic's AI, to do much of the
  heavy lifting under my direction: I decide what to build and how it should
  behave, and I test it on my own machines. It saves me a lot of time, and
  the result is quite OK.
- **Alpha, beta, dev, and maybe forever.** Most things here are alpha, beta
  or dev, and may stay that way. Maybe one day there will be a real stable
  release, but given how fast development moves, and how I am as a person,
  maybe never :)

| Label | Meaning |
|---|---|
| dev | Under active construction; may not build, install or work yet. |
| alpha | Works on my machines, but incomplete or rough; expect breaking changes. |
| beta | In daily use on my machines and mostly complete; rough edges remain. |

## License

MIT License, see [LICENSE](LICENSE). Copyright (c) 2026 Nicklas Rudolfsson.
