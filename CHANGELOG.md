# Changelog

## 0.2.0 (2026-12-12)

Nirufont via NIRUKIT 0.11.0; old fonts remain the fallback. The text is
drawn in Nirufont Mono (NIRUKIT's font pattern: Nirufont Mono,
JetBrainsMono Nerd Font, JetBrains Mono, DejaVu Sans Mono) when Nirufont
is installed; without it the app looks as before. A `font_path` the user
set still wins.

## 0.1.0 (2026-12-09)

The first release, for NIRUX 0.15.0 (phase 9); needs NIRUWM with the phase 9
`niructl` commands (`layouts --json`, `layout set/ratio/master/scroll width`,
`subscribe`).

- Every layout from `niructl layouts --json`, in its order, as a card with a
  live mini diagram drawn with the number of windows on the focused workspace
  (at least 1, at most 8), its label, key and description. The layout in use
  is marked "in use"; the footer repeats the selected layout's description.
- Arrows or `h`/`j`/`k`/`l` select, `Enter` uses the layout and closes,
  `Space` or a click uses it and stays open, `Esc` closes, `?`/`F1` show the
  keys (NIRUKIT's key standard and help overlay).
- Master area controls (`-`/`+`, `d`/`i` and buttons) and the Scroll layout's
  column width presets 1/3, 1/2, 2/3 and full (`1` to `4`, `w`), through
  `niructl layout ratio set`, `layout master set` and `layout scroll width`.
- Live: `niructl subscribe` (layout, workspace and window events) updates the
  diagrams, the layout in use, the ratio, master count and column width while
  the window is open; the window count comes from the X server
  (`_NET_CLIENT_LIST`). The stream is started again after it ends (a
  `restart-wm`), with a backoff, and ends with the window.
- Opens as a small floating dialog centred on the focused screen (from
  `_NIRUWM_MONITORS`); a second start closes it, so one key toggles it.
- `nirulayout --list [--json]` prints the layouts for scripts.
- Diagrams for every NIRUWM 0.43 layout (tile, left, bstack,
  bstack-horizontal, monocle, deck, centered, centeredfloat, grid,
  gaplessgrid, fibonacci, floating, scroll); an unknown layout is drawn as a
  grid.
- A command NIRUWM refuses shows "Could not ..." with its reason and puts
  the diagrams back to the values NIRUWM last confirmed.
- Tested end to end against a real NIRUWM 0.43 build in Xvfb
  (`tests/real-niruwm.sh`).
- About 3 ms to the first frame with the cached layout list, about 12 ms
  without it (Xvfb on othala, `NIRULAYOUT_TIMING=1`).
