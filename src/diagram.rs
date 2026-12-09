//! The mini diagrams: where each window of a workspace goes in a layout, in
//! unit coordinates (0..1 across and down the screen). Pure geometry, so
//! every layout is covered by unit tests; the window draws the cells at any
//! size with [`to_px`].
//!
//! The shapes follow NIRUWM's layouts closely enough to recognise them at a
//! glance; they are pictures, not the window manager's own arithmetic (no
//! gaps, no size hints, no borders).

/// The most windows a diagram shows: more would be too small to read.
pub const MAX_WINDOWS: usize = 8;

/// What a cell stands for, which sets how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A window in the master area.
    Master,
    /// A window in the stack.
    Stack,
    /// A window hidden behind the one in front (monocle, deck).
    Behind,
    /// A floating window, drawn over the tiled ones.
    Floating,
    /// A column outside the visible part of a scrolling workspace.
    Offscreen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub kind: Kind,
}

impl Cell {
    const fn new(x: f32, y: f32, w: f32, h: f32, kind: Kind) -> Self {
        Cell { x, y, w, h, kind }
    }

    fn transposed(self) -> Self {
        Cell::new(self.y, self.x, self.h, self.w, self.kind)
    }

    fn mirrored(self) -> Self {
        Cell::new(1.0 - self.x - self.w, self.y, self.w, self.h, self.kind)
    }

    /// Tiled: it takes part in covering the screen.
    #[cfg(test)]
    pub fn tiled(&self) -> bool {
        matches!(self.kind, Kind::Master | Kind::Stack)
    }
}

/// The scroll layout's column width presets, as `niructl layout scroll
/// width` names them.
pub const COLUMN_WIDTHS: &[&str] = &["1/3", "1/2", "2/3", "full"];

/// A column width name as a fraction of the screen (1/2 when unknown).
pub fn column_fraction(name: &str) -> f32 {
    match name.trim() {
        "full" | "1" | "1/1" => 1.0,
        other => match other.split_once('/') {
            Some((a, b)) => match (a.trim().parse::<f32>(), b.trim().parse::<f32>()) {
                (Ok(a), Ok(b)) if b > 0.0 && a > 0.0 && a <= b => a / b,
                _ => 0.5,
            },
            None => other
                .parse::<f32>()
                .ok()
                .filter(|v| *v > 0.0 && *v <= 1.0)
                .unwrap_or(0.5),
        },
    }
}

/// What the diagram depends on besides the layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// Windows on the workspace (shown from 1 to [`MAX_WINDOWS`]).
    pub windows: usize,
    /// The master area's share of the screen.
    pub ratio: f32,
    /// Windows in the master area.
    pub masters: usize,
    /// The scroll layout's column width (`1/2`, `full`, ...).
    pub column: String,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            windows: 3,
            ratio: 0.55,
            masters: 1,
            column: "1/2".into(),
        }
    }
}

/// Which shape a layout name draws. Names other window managers use for
/// the same shape are understood too; an unknown layout is drawn as a grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Tile,
    Left,
    Bstack,
    BstackHoriz,
    Monocle,
    Deck,
    Centered,
    CenteredFloat,
    Spiral,
    Dwindle,
    Grid,
    GaplessGrid,
    HorizGrid,
    Columns,
    Rows,
    Floating,
    Scroll,
}

pub fn shape(name: &str) -> Shape {
    match name.trim().to_ascii_lowercase().as_str() {
        "tile" | "tiled" | "tall" | "master" => Shape::Tile,
        "left" | "rtile" | "lefttile" | "mirror" => Shape::Left,
        "bstack" | "bottomstack" | "bottom" => Shape::Bstack,
        "bstack-horizontal" | "bstackhoriz" | "bstackh" | "bottomstackhoriz" => Shape::BstackHoriz,
        "monocle" | "max" | "full" | "tabbed" => Shape::Monocle,
        "deck" => Shape::Deck,
        "centered" | "centeredmaster" | "centre" | "center" => Shape::Centered,
        "centeredfloat" | "centeredfloatingmaster" => Shape::CenteredFloat,
        "fibonacci" | "spiral" => Shape::Spiral,
        "dwindle" => Shape::Dwindle,
        "gaplessgrid" | "gapless-grid" => Shape::GaplessGrid,
        "horizgrid" | "hgrid" => Shape::HorizGrid,
        "columns" | "col" | "cols" | "threecol" | "3col" => Shape::Columns,
        "rows" | "row" => Shape::Rows,
        "floating" | "float" | "none" => Shape::Floating,
        "scroll" | "scrolling" | "paper" => Shape::Scroll,
        _ => Shape::Grid,
    }
}

/// The cells of `layout` for `p`, back to front: cells behind come first,
/// floating windows last.
pub fn cells(layout: &str, p: &Params) -> Vec<Cell> {
    let n = p.windows.clamp(1, MAX_WINDOWS);
    let ratio = if p.ratio.is_finite() {
        p.ratio.clamp(0.1, 0.9)
    } else {
        0.55
    };
    let m = p.masters.min(n);
    match shape(layout) {
        Shape::Tile => tile(n, m, ratio),
        Shape::Left => tile(n, m, ratio).into_iter().map(Cell::mirrored).collect(),
        Shape::Bstack => tile(n, m, ratio)
            .into_iter()
            .map(Cell::transposed)
            .collect(),
        Shape::BstackHoriz => bstack_horiz(n, m, ratio),
        Shape::Monocle => monocle(n),
        Shape::Deck => deck(n, m, ratio),
        Shape::Centered => centered(n, m, ratio),
        Shape::CenteredFloat => centered_float(n, m),
        Shape::Spiral => spiral(n, ratio, true),
        Shape::Dwindle => spiral(n, ratio, false),
        Shape::Grid => grid(n),
        Shape::GaplessGrid => gapless_grid(n),
        Shape::HorizGrid => horiz_grid(n),
        Shape::Columns => even(n, false),
        Shape::Rows => even(n, true),
        Shape::Floating => floating(n),
        Shape::Scroll => scroll(n, column_fraction(&p.column)),
    }
}

/// `count` equal slices of `len` from `start` along one axis.
fn slices(count: usize, start: f32, len: f32) -> impl Iterator<Item = (f32, f32)> {
    let step = len / count.max(1) as f32;
    (0..count).map(move |i| (start + step * i as f32, step))
}

/// Master column on the left (`ratio` wide), the stack on the right.
fn tile(n: usize, m: usize, ratio: f32) -> Vec<Cell> {
    let s = n - m;
    let mw = match (m, s) {
        (0, _) => 0.0,
        (_, 0) => 1.0,
        _ => ratio,
    };
    let mut out = Vec::with_capacity(n);
    out.extend(slices(m, 0.0, 1.0).map(|(y, h)| Cell::new(0.0, y, mw, h, Kind::Master)));
    out.extend(slices(s, 0.0, 1.0).map(|(y, h)| Cell::new(mw, y, 1.0 - mw, h, Kind::Stack)));
    out
}

/// Masters side by side on top, the stack as full-width rows below.
fn bstack_horiz(n: usize, m: usize, ratio: f32) -> Vec<Cell> {
    let s = n - m;
    let mh = match (m, s) {
        (0, _) => 0.0,
        (_, 0) => 1.0,
        _ => ratio,
    };
    let mut out = Vec::with_capacity(n);
    out.extend(slices(m, 0.0, 1.0).map(|(x, w)| Cell::new(x, 0.0, w, mh, Kind::Master)));
    out.extend(slices(s, mh, 1.0 - mh).map(|(y, h)| Cell::new(0.0, y, 1.0, h, Kind::Stack)));
    out
}

/// One window fills the screen; the others wait behind it.
fn monocle(n: usize) -> Vec<Cell> {
    let mut out: Vec<Cell> = (1..n)
        .map(|_| Cell::new(0.0, 0.0, 1.0, 1.0, Kind::Behind))
        .collect();
    out.push(Cell::new(0.0, 0.0, 1.0, 1.0, Kind::Master));
    out
}

/// Like tile, but the stack shows one window at a time.
fn deck(n: usize, m: usize, ratio: f32) -> Vec<Cell> {
    let s = n - m;
    let mw = match (m, s) {
        (0, _) => 0.0,
        (_, 0) => 1.0,
        _ => ratio,
    };
    let mut out = Vec::with_capacity(n);
    if s > 0 {
        for _ in 1..s {
            out.push(Cell::new(mw, 0.0, 1.0 - mw, 1.0, Kind::Behind));
        }
        out.push(Cell::new(mw, 0.0, 1.0 - mw, 1.0, Kind::Stack));
    }
    out.extend(slices(m, 0.0, 1.0).map(|(y, h)| Cell::new(0.0, y, mw, h, Kind::Master)));
    out
}

/// The master area in the middle, the stack on both sides (right first).
fn centered(n: usize, m: usize, ratio: f32) -> Vec<Cell> {
    let s = n - m;
    if m == 0 || s <= 1 {
        return tile(n, m, ratio);
    }
    let side = (1.0 - ratio) / 2.0;
    let right = s.div_ceil(2);
    let left = s - right;
    let mut out = Vec::with_capacity(n);
    out.extend(slices(m, 0.0, 1.0).map(|(y, h)| Cell::new(side, y, ratio, h, Kind::Master)));
    out.extend(
        slices(right, 0.0, 1.0).map(|(y, h)| Cell::new(side + ratio, y, side, h, Kind::Stack)),
    );
    out.extend(slices(left, 0.0, 1.0).map(|(y, h)| Cell::new(0.0, y, side, h, Kind::Stack)));
    out
}

/// The stack tiled side by side, the master floating over the middle at
/// 70 % of the height.
fn centered_float(n: usize, m: usize) -> Vec<Cell> {
    let m = m.max(1).min(n);
    let s = n - m;
    let mut out = Vec::with_capacity(n);
    out.extend(slices(s, 0.0, 1.0).map(|(x, w)| Cell::new(x, 0.0, w, 1.0, Kind::Stack)));
    let (w, h) = (0.7, 0.7);
    let (x0, y0) = ((1.0 - w) / 2.0, (1.0 - h) / 2.0);
    out.extend(slices(m, x0, w).map(|(x, mw)| Cell::new(x, y0, mw, h, Kind::Floating)));
    out
}

/// Each window takes part of what is left: the first `ratio` of the
/// width, then halves, turning round the screen (`spiral`) or always to the
/// bottom right (`dwindle`).
fn spiral(n: usize, ratio: f32, turn: bool) -> Vec<Cell> {
    let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, 1.0f32, 1.0f32);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let kind = if i == 0 { Kind::Master } else { Kind::Stack };
        if i == n - 1 {
            out.push(Cell::new(x, y, w, h, kind));
            break;
        }
        let share = if i == 0 { ratio } else { 0.5 };
        let step = if turn { i % 4 } else { i % 2 };
        match step {
            // Split across: the window on the left.
            0 => {
                let cw = w * share;
                out.push(Cell::new(x, y, cw, h, kind));
                x += cw;
                w -= cw;
            }
            // Split down: the window on top.
            1 => {
                let ch = h * share;
                out.push(Cell::new(x, y, w, ch, kind));
                y += ch;
                h -= ch;
            }
            // The window on the right.
            2 => {
                let cw = w * share;
                out.push(Cell::new(x + w - cw, y, cw, h, kind));
                w -= cw;
            }
            // The window at the bottom.
            _ => {
                let ch = h * share;
                out.push(Cell::new(x, y + h - ch, w, ch, kind));
                h -= ch;
            }
        }
    }
    out
}

/// As square a grid as fits; the last row's windows share its width.
fn grid(n: usize) -> Vec<Cell> {
    let cols = (1..=n).find(|c| c * c >= n).unwrap_or(1);
    let rows = n.div_ceil(cols);
    let h = 1.0 / rows as f32;
    let mut out = Vec::with_capacity(n);
    for r in 0..rows {
        let in_row = (n - r * cols).min(cols);
        let y = r as f32 * h;
        out.extend(slices(in_row, 0.0, 1.0).map(|(x, w)| {
            Cell::new(
                x,
                y,
                w,
                h,
                if r == 0 && x == 0.0 {
                    Kind::Master
                } else {
                    Kind::Stack
                },
            )
        }));
    }
    out
}

/// Columns as in dwm's gaplessgrid: as square as fits, the last columns
/// one window taller when the count does not divide.
fn gapless_grid(n: usize) -> Vec<Cell> {
    let mut cols = (1..=n).find(|c| c * c >= n).unwrap_or(1);
    // Five windows: two columns, not three (dwm's rule).
    if n == 5 {
        cols = 2;
    }
    let base = n / cols;
    let extra = n % cols;
    let w = 1.0 / cols as f32;
    let mut out = Vec::with_capacity(n);
    for c in 0..cols {
        let rows = base + usize::from(c >= cols - extra);
        let x = c as f32 * w;
        out.extend(slices(rows, 0.0, 1.0).map(|(y, h)| Cell::new(x, y, w, h, Kind::Stack)));
    }
    out[0].kind = Kind::Master;
    out
}

/// Two rows: the first half of the windows on top.
fn horiz_grid(n: usize) -> Vec<Cell> {
    if n == 1 {
        return vec![Cell::new(0.0, 0.0, 1.0, 1.0, Kind::Master)];
    }
    let top = n.div_ceil(2);
    let mut out = Vec::with_capacity(n);
    out.extend(slices(top, 0.0, 1.0).map(|(x, w)| Cell::new(x, 0.0, w, 0.5, Kind::Stack)));
    out.extend(slices(n - top, 0.0, 1.0).map(|(x, w)| Cell::new(x, 0.5, w, 0.5, Kind::Stack)));
    out[0].kind = Kind::Master;
    out
}

/// Equal columns (or rows).
fn even(n: usize, rows: bool) -> Vec<Cell> {
    slices(n, 0.0, 1.0)
        .enumerate()
        .map(|(i, (a, len))| {
            let kind = if i == 0 { Kind::Master } else { Kind::Stack };
            if rows {
                Cell::new(0.0, a, 1.0, len, kind)
            } else {
                Cell::new(a, 0.0, len, 1.0, kind)
            }
        })
        .collect()
}

/// Windows where they were put, overlapping.
fn floating(n: usize) -> Vec<Cell> {
    (0..n)
        .map(|i| {
            let k = i as f32;
            let x = 0.06 + (k * 0.09) % 0.42;
            let y = 0.08 + (k * 0.11) % 0.36;
            Cell::new(x, y, 0.5, 0.52, Kind::Floating)
        })
        .collect()
}

/// One window per column, `width` of the screen each, from the left;
/// columns past the right edge are off screen.
fn scroll(n: usize, width: f32) -> Vec<Cell> {
    let width = width.clamp(0.1, 1.0);
    (0..n)
        .map(|i| {
            let x = i as f32 * width;
            let kind = if x >= 1.0 - 1e-4 {
                Kind::Offscreen
            } else if i == 0 {
                Kind::Master
            } else {
                Kind::Stack
            };
            let w = if kind == Kind::Offscreen {
                width
            } else {
                width.min(1.0 - x)
            };
            Cell::new(x, 0.0, w, 1.0, kind)
        })
        .collect()
}

/// A cell in device pixels inside `area` (x, y, w, h), edges rounded so
/// that neighbours meet, then `gap` pixels taken off every side.
pub fn to_px(c: &Cell, area: (i32, i32, i32, i32), gap: i32) -> (i32, i32, i32, i32) {
    let (ax, ay, aw, ah) = area;
    let edge = |v: f32, len: i32| (v * len as f32).round() as i32;
    let x0 = ax + edge(c.x, aw);
    let x1 = ax + edge(c.x + c.w, aw);
    let y0 = ay + edge(c.y, ah);
    let y1 = ay + edge(c.y + c.h, ah);
    let w = (x1 - x0 - 2 * gap).max(1);
    let h = (y1 - y0 - 2 * gap).max(1);
    (x0 + gap, y0 + gap, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TILING: &[&str] = &[
        "tile",
        "left",
        "bstack",
        "bstackhoriz",
        "bstack-horizontal",
        "gaplessgrid",
        "deck",
        "centered",
        "fibonacci",
        "dwindle",
        "grid",
        "horizgrid",
        "columns",
        "rows",
        "monocle",
    ];

    fn p(windows: usize, ratio: f32, masters: usize) -> Params {
        Params {
            windows,
            ratio,
            masters,
            column: "1/2".into(),
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn overlap(a: &Cell, b: &Cell) -> f32 {
        let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
        let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
        if w > 1e-5 && h > 1e-5 {
            w * h
        } else {
            0.0
        }
    }

    #[test]
    fn every_layout_stays_on_screen_for_every_window_count() {
        let names = TILING
            .iter()
            .chain(["floating", "centeredfloat", "scroll", "unknown"].iter());
        for name in names {
            for n in 1..=MAX_WINDOWS {
                for m in 0..=3 {
                    for ratio in [0.1, 0.55, 0.9] {
                        let cs = cells(name, &p(n, ratio, m));
                        assert_eq!(cs.len(), n, "{name} n={n} m={m}");
                        for c in cs.iter().filter(|c| c.kind != Kind::Offscreen) {
                            assert!(c.w > 0.0 && c.h > 0.0, "{name} {c:?}");
                            assert!(c.x >= -1e-5 && c.y >= -1e-5, "{name} {c:?}");
                            assert!(c.x + c.w <= 1.0 + 1e-4, "{name} n={n} {c:?}");
                            assert!(c.y + c.h <= 1.0 + 1e-4, "{name} n={n} {c:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn tiling_layouts_cover_the_screen_without_overlap() {
        for name in TILING {
            for n in 1..=MAX_WINDOWS {
                for m in 0..=3 {
                    let cs = cells(name, &p(n, 0.6, m));
                    let tiled: Vec<&Cell> = cs.iter().filter(|c| c.tiled()).collect();
                    let area: f32 = tiled.iter().map(|c| c.w * c.h).sum();
                    assert!(near(area, 1.0), "{name} n={n} m={m} area {area}");
                    for (i, a) in tiled.iter().enumerate() {
                        for b in &tiled[i + 1..] {
                            assert!(overlap(a, b) == 0.0, "{name} n={n} {a:?} {b:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_window_count_is_at_least_one_and_capped() {
        assert_eq!(cells("tile", &p(0, 0.5, 1)).len(), 1);
        assert_eq!(cells("tile", &p(40, 0.5, 1)).len(), MAX_WINDOWS);
    }

    #[test]
    fn tile_follows_ratio_and_master_count() {
        let cs = cells("tile", &p(3, 0.55, 1));
        assert_eq!(cs[0].kind, Kind::Master);
        assert!(near(cs[0].w, 0.55) && near(cs[0].h, 1.0));
        assert!(near(cs[1].x, 0.55) && near(cs[1].h, 0.5));
        let cs = cells("tile", &p(4, 0.5, 2));
        assert_eq!(cs.iter().filter(|c| c.kind == Kind::Master).count(), 2);
        assert!(near(cs[1].y, 0.5));
        // One window, or every window a master: the master area is the screen.
        assert!(near(cells("tile", &p(1, 0.55, 1))[0].w, 1.0));
        assert!(near(cells("tile", &p(2, 0.55, 3))[1].w, 1.0));
        // No master: the stack is the screen.
        let cs = cells("tile", &p(2, 0.55, 0));
        assert!(cs.iter().all(|c| c.kind == Kind::Stack && near(c.w, 1.0)));
        // A silly ratio is kept sensible.
        assert!(near(cells("tile", &p(2, 7.0, 1))[0].w, 0.9));
        assert!(near(cells("tile", &p(2, f32::NAN, 1))[0].w, 0.55));
    }

    #[test]
    fn left_mirrors_tile_and_bstack_turns_it() {
        let cs = cells("left", &p(3, 0.6, 1));
        assert!(near(cs[0].x, 0.4) && near(cs[0].w, 0.6));
        assert!(near(cs[1].x, 0.0));
        let cs = cells("bstack", &p(3, 0.6, 1));
        assert!(near(cs[0].h, 0.6) && near(cs[0].w, 1.0));
        assert!(near(cs[1].y, 0.6) && near(cs[1].w, 0.5) && near(cs[2].x, 0.5));
        let cs = cells("bstackhoriz", &p(3, 0.6, 1));
        assert!(near(cs[1].w, 1.0) && near(cs[1].h, 0.2) && near(cs[2].y, 0.8));
    }

    #[test]
    fn monocle_and_deck_put_windows_behind() {
        let cs = cells("monocle", &p(4, 0.5, 1));
        assert_eq!(cs.iter().filter(|c| c.kind == Kind::Behind).count(), 3);
        assert_eq!(cs.last().unwrap().kind, Kind::Master);
        let cs = cells("deck", &p(4, 0.5, 1));
        assert_eq!(cs.iter().filter(|c| c.kind == Kind::Behind).count(), 2);
        assert_eq!(cs.iter().filter(|c| c.kind == Kind::Stack).count(), 1);
    }

    #[test]
    fn centered_puts_the_master_in_the_middle() {
        let cs = cells("centered", &p(3, 0.5, 1));
        assert!(near(cs[0].x, 0.25) && near(cs[0].w, 0.5));
        assert!(cs[1..].iter().any(|c| near(c.x, 0.0)));
        assert!(cs[1..].iter().any(|c| near(c.x, 0.75)));
        // With one stack window it is tile.
        assert_eq!(
            cells("centered", &p(2, 0.5, 1)),
            cells("tile", &p(2, 0.5, 1))
        );
        let cs = cells("centeredfloat", &p(3, 0.5, 1));
        assert_eq!(cs.last().unwrap().kind, Kind::Floating);
        assert!(near(cs.last().unwrap().h, 0.7));
    }

    #[test]
    fn spiral_turns_and_dwindle_does_not() {
        let s = cells("fibonacci", &p(4, 0.5, 1));
        let d = cells("dwindle", &p(4, 0.5, 1));
        // The third window: right of the rest in a spiral, left in dwindle.
        assert!(near(s[2].x, 0.75) && near(d[2].x, 0.5));
        assert!(near(cells("spiral", &p(2, 0.6, 1))[0].w, 0.6));
    }

    #[test]
    fn grids_fill_rows() {
        let cs = cells("grid", &p(5, 0.5, 1));
        // 3 columns, 2 rows; the second row's two windows share its width.
        assert!(near(cs[0].w, 1.0 / 3.0) && near(cs[3].w, 0.5) && near(cs[3].y, 0.5));
        let cs = cells("horizgrid", &p(3, 0.5, 1));
        assert!(near(cs[0].w, 0.5) && near(cs[2].w, 1.0) && near(cs[2].y, 0.5));
        assert_eq!(
            cells("something-new", &p(4, 0.5, 1)),
            cells("grid", &p(4, 0.5, 1))
        );
        // Gapless: 5 windows in two columns of 2 and 3; 7 in 3 columns.
        let cs = cells("gaplessgrid", &p(5, 0.5, 1));
        assert!(near(cs[0].w, 0.5) && near(cs[0].h, 0.5) && near(cs[2].h, 1.0 / 3.0));
        let cs = cells("gaplessgrid", &p(7, 0.5, 1));
        assert!(near(cs[0].w, 1.0 / 3.0) && near(cs[0].h, 0.5) && near(cs[6].h, 1.0 / 3.0));
        assert_eq!(shape("bstack-horizontal"), Shape::BstackHoriz);
    }

    #[test]
    fn scroll_follows_the_column_width() {
        let mut q = p(4, 0.5, 1);
        q.column = "1/3".into();
        let cs = cells("scroll", &q);
        assert_eq!(cs.iter().filter(|c| c.kind == Kind::Offscreen).count(), 1);
        assert!(near(cs[1].w, 1.0 / 3.0));
        q.column = "2/3".into();
        let cs = cells("scroll", &q);
        // One whole column, part of the next, the rest off screen.
        assert!(near(cs[1].x, 2.0 / 3.0) && near(cs[1].w, 1.0 / 3.0));
        assert_eq!(cs.iter().filter(|c| c.kind == Kind::Offscreen).count(), 2);
        q.column = "full".into();
        assert_eq!(
            cells("scroll", &q)
                .iter()
                .filter(|c| c.kind == Kind::Offscreen)
                .count(),
            3
        );
    }

    #[test]
    fn column_widths_parse() {
        assert!(near(column_fraction("1/3"), 1.0 / 3.0));
        assert!(near(column_fraction("full"), 1.0));
        assert!(near(column_fraction("0.75"), 0.75));
        assert!(near(column_fraction("nonsense"), 0.5));
        assert!(near(column_fraction("3/0"), 0.5));
        for w in COLUMN_WIDTHS {
            assert!(column_fraction(w) > 0.3);
        }
    }

    #[test]
    fn neighbours_meet_in_pixels() {
        let area = (10, 20, 101, 57);
        for name in TILING {
            let cs = cells(name, &p(5, 0.55, 1));
            let px: Vec<_> = cs
                .iter()
                .filter(|c| c.tiled())
                .map(|c| to_px(c, area, 0))
                .collect();
            let sum: i32 = px.iter().map(|r| r.2 * r.3).sum();
            assert_eq!(sum, 101 * 57, "{name}");
            for r in &px {
                assert!(r.0 >= 10 && r.1 >= 20 && r.0 + r.2 <= 111 && r.1 + r.3 <= 77);
            }
        }
        assert_eq!(
            to_px(
                &Cell::new(0.0, 0.0, 1.0, 1.0, Kind::Master),
                (0, 0, 40, 20),
                2
            ),
            (2, 2, 36, 16)
        );
    }
}
