//! The window: every layout as a card with a live mini diagram of the
//! focused workspace (as many windows as it really has), the master area
//! and scroll column controls, and the help overlay. State comes from the X
//! server (screens, windows) and from `niructl subscribe` (layout, master
//! ratio and count, column width); every change goes through `niructl`.
use crate::diagram::{self, Cell, Kind, Params, COLUMN_WIDTHS};
use crate::ipc::{Event, Feed, LayoutInfo};
use crate::keymap::{self, K};
use crate::xstate;
use nirukit::canvas::Rect;
use nirukit::keys::{Help, Keymap};
use nirukit::look::{self, px, Tone};
use nirukit::shell::{App, Frame, KeyEv, Mouse, Redraw};
use nirukit::text::{Size, Text};
use nirukit::theme::{blend, Theme};
use nirukit::x::X;
use std::time::Instant;
use x11rb::protocol::xproto::{AtomEnum, PropMode, Window};
use x11rb::protocol::Event as XEvent;
use x11rb::wrapper::ConnectionExt as _;

// Logical pixels, times the UI scale through `look::px`.
const PAD: i32 = 16;
const GAP: i32 = 12;
const CARD_W: i32 = 188;
const CARD_PAD: i32 = 10;
const HEAD_H: i32 = 30;
const CTL_H: i32 = 40;
const FOOT_H: i32 = 40;
const LINE: i32 = 20;
const SMALL: i32 = 17;

/// The columns of cards for `n` layouts.
pub fn columns(n: usize) -> usize {
    match n {
        0 => 1,
        1..=4 => n,
        5..=8 => 4,
        _ => 5,
    }
}

/// The diagram's height for its width at a screen's aspect ratio.
fn diagram_h(w: i32, aspect: f32) -> i32 {
    ((w as f32 / aspect.clamp(1.0, 3.6)).round() as i32).clamp(w / 4, w * 3 / 4)
}

fn card_h(aspect: f32) -> i32 {
    CARD_PAD + diagram_h(CARD_W - 2 * CARD_PAD, aspect) + 8 + LINE + SMALL + SMALL + CARD_PAD
}

/// The window's logical size for `n` layouts on a screen of `aspect`.
pub fn window_size(n: usize, aspect: f32) -> (u16, u16) {
    let cols = columns(n) as i32;
    let rows = n.max(1).div_ceil(cols as usize) as i32;
    let w = 2 * PAD + cols * CARD_W + (cols - 1) * GAP;
    // Room for the controls row, however few layouts there are.
    let w = w.max(2 * PAD + 4 * CARD_W + 3 * GAP);
    let h = PAD + HEAD_H + rows * card_h(aspect) + (rows - 1) * GAP + GAP + CTL_H + FOOT_H + PAD;
    (w as u16, h as u16)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ctl {
    RatioDown,
    RatioUp,
    MasterDown,
    MasterUp,
    Width(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Card(usize),
    Ctl(Ctl),
}

/// What the window starts with (read by `main` before the window exists).
pub struct Start {
    pub layouts: Result<Vec<LayoutInfo>, String>,
    pub monitor: usize,
    pub monitor_name: String,
    pub desktop: Option<u32>,
    pub workspace: u32,
    pub layout: String,
    pub windows: usize,
    pub aspect: f32,
}

pub struct LayoutApp {
    keys: Keymap<K>,
    help: Help,
    feed: Feed,
    layouts: Vec<LayoutInfo>,
    error: Option<String>,
    sel: usize,
    hover: Option<Hit>,
    monitor: usize,
    monitor_name: String,
    desktop: Option<u32>,
    workspace: u32,
    /// The workspace number the event stream uses for this screen.
    stream_workspace: Option<i64>,
    current: String,
    params: Params,
    /// The values NIRUWM last confirmed: a command that fails puts the
    /// diagrams back to them.
    confirmed: Params,
    aspect: f32,
    recount: bool,
    atoms: Option<xstate::Atoms>,
    win: Window,
    w: i32,
    h: i32,
    cards: Vec<Rect>,
    ctls: Vec<(Rect, Ctl)>,
    status: Option<(String, Tone, Instant)>,
    quit: bool,
    resized_for: usize,
    want_size: Option<(u32, u32)>,
}

impl LayoutApp {
    pub fn new(s: Start, feed: Feed) -> Self {
        let (layouts, error) = match s.layouts {
            Ok(l) => (l, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let sel = layouts.iter().position(|l| l.name == s.layout).unwrap_or(0);
        let n = layouts.len();
        LayoutApp {
            keys: keymap::table(),
            help: Help::default(),
            feed,
            layouts,
            error,
            sel,
            hover: None,
            monitor: s.monitor,
            monitor_name: s.monitor_name,
            desktop: s.desktop,
            workspace: s.workspace,
            stream_workspace: None,
            current: s.layout,
            params: Params {
                windows: s.windows,
                ..Params::default()
            },
            confirmed: Params::default(),
            aspect: s.aspect,
            recount: false,
            atoms: None,
            win: 0,
            w: 1,
            h: 1,
            cards: Vec::new(),
            ctls: Vec::new(),
            status: None,
            quit: false,
            resized_for: n,
            want_size: None,
        }
    }

    fn arrange(&mut self) {
        let n = self.layouts.len();
        let cw = px(CARD_W);
        let gap = px(GAP);
        let avail = self.w - 2 * px(PAD);
        let fit = ((avail + gap) / (cw + gap)).max(1) as usize;
        let cols = columns(n).min(fit);
        let ch = px(card_h(self.aspect));
        let used = cols as i32 * cw + (cols as i32 - 1) * gap;
        let x0 = (self.w - used) / 2;
        let y0 = px(PAD + HEAD_H);
        self.cards = (0..n)
            .map(|i| {
                let (r, c) = ((i / cols) as i32, (i % cols) as i32);
                Rect::new(x0 + c * (cw + gap), y0 + r * (ch + gap), cw, ch)
            })
            .collect();
        // The controls: one row above the footer.
        let y = self.h - px(PAD + FOOT_H + CTL_H) + px(6);
        let b = px(28);
        let mut x = px(PAD);
        self.ctls.clear();
        let mut push = |x: &mut i32, w: i32, c: Ctl, after: i32| {
            self.ctls.push((Rect::new(*x, y, w, b), c));
            *x += w + after;
        };
        // "Master area  [-] 55 % [+]"
        x += px(104);
        push(&mut x, b, Ctl::RatioDown, px(58));
        push(&mut x, b, Ctl::RatioUp, px(28));
        x += px(70);
        push(&mut x, b, Ctl::MasterDown, px(30));
        push(&mut x, b, Ctl::MasterUp, px(28));
        x += px(70);
        for i in 0..COLUMN_WIDTHS.len() as u8 {
            push(&mut x, px(40), Ctl::Width(i), px(4));
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        if let Some(i) = self.cards.iter().position(|r| r.contains(x, y)) {
            return Some(Hit::Card(i));
        }
        self.ctls
            .iter()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, c)| Hit::Ctl(*c))
    }

    fn cols(&self) -> usize {
        let n = self.layouts.len();
        if n == 0 {
            return 1;
        }
        let top = self.cards.first().map(|r| r.y);
        self.cards
            .iter()
            .take_while(|r| Some(r.y) == top)
            .count()
            .max(1)
    }

    fn scroll_on(&self) -> bool {
        diagram::shape(&self.current) == diagram::Shape::Scroll
    }

    fn say(&mut self, msg: String, tone: Tone) {
        self.status = Some((msg, tone, Instant::now() + look::toast_duration(tone)));
    }

    /// Use the selected layout; `close` waits for `niructl` and closes
    /// when it worked.
    fn apply(&mut self, close: bool) -> Redraw {
        let Some(l) = self.layouts.get(self.sel) else {
            return Redraw::None;
        };
        let name = l.name.clone();
        if close {
            match crate::ipc::run(&["layout", "set", &name]) {
                Ok(_) => self.quit = true,
                Err(e) => self.say(look::could_not("use the layout", &e), Tone::Error),
            }
        } else {
            self.feed.command(
                "use the layout",
                vec!["layout".into(), "set".into(), name.clone()],
            );
        }
        self.current = name;
        Redraw::Full
    }

    fn control(&mut self, c: Ctl) -> Redraw {
        let (what, args): (&str, Vec<&str>) = match c {
            Ctl::RatioDown => {
                self.params.ratio = (self.params.ratio - 0.05).max(0.1);
                ("change the master area", vec!["ratio", "set", "-0.05"])
            }
            Ctl::RatioUp => {
                self.params.ratio = (self.params.ratio + 0.05).min(0.9);
                ("change the master area", vec!["ratio", "set", "+0.05"])
            }
            Ctl::MasterDown => {
                self.params.masters = self.params.masters.saturating_sub(1);
                ("change the master count", vec!["master", "set", "-1"])
            }
            Ctl::MasterUp => {
                self.params.masters = (self.params.masters + 1).min(diagram::MAX_WINDOWS);
                ("change the master count", vec!["master", "set", "+1"])
            }
            Ctl::Width(i) => {
                if !self.scroll_on() {
                    self.say(
                        "Column widths belong to the Scroll layout: use it first".into(),
                        Tone::Info,
                    );
                    return Redraw::Full;
                }
                let w = COLUMN_WIDTHS[(i as usize).min(COLUMN_WIDTHS.len() - 1)];
                self.params.column = w.into();
                ("change the column width", vec!["scroll", "width", w])
            }
        };
        let mut argv = vec!["layout".to_string()];
        argv.extend(args.iter().map(|s| s.to_string()));
        self.feed.command(what, argv);
        Redraw::Full
    }

    fn act(&mut self, a: K) -> Redraw {
        let n = self.layouts.len();
        let cols = self.cols();
        let last = n.saturating_sub(1);
        match a {
            K::Help => self.help.toggle(),
            K::Close | K::Quit => self.quit = true,
            K::Left => self.sel = self.sel.saturating_sub(1),
            K::Right => self.sel = (self.sel + 1).min(last),
            K::Up => {
                if self.sel >= cols {
                    self.sel -= cols
                }
            }
            K::Down => self.sel = (self.sel + cols).min(last),
            K::First => self.sel = 0,
            K::Last => self.sel = last,
            K::Apply => return self.apply(true),
            K::Try => return self.apply(false),
            K::RatioDown => return self.control(Ctl::RatioDown),
            K::RatioUp => return self.control(Ctl::RatioUp),
            K::MasterDown => return self.control(Ctl::MasterDown),
            K::MasterUp => return self.control(Ctl::MasterUp),
            K::Width(i) => return self.control(Ctl::Width(i)),
            K::WidthNext => {
                let i = COLUMN_WIDTHS
                    .iter()
                    .position(|w| *w == self.params.column)
                    .map_or(0, |i| (i + 1) % COLUMN_WIDTHS.len());
                return self.control(Ctl::Width(i as u8));
            }
        }
        Redraw::Full
    }

    fn mine(&self, monitor: usize, workspace: i64) -> bool {
        monitor == self.monitor
            && (workspace < 0 || self.stream_workspace.is_none_or(|w| w == workspace))
    }

    fn event(&mut self, e: Event) -> bool {
        let confirms = matches!(e, Event::Hello(_) | Event::Layout { .. });
        let changed = self.apply_event(e);
        if confirms {
            self.confirmed = self.params.clone();
        }
        changed
    }

    fn apply_event(&mut self, e: Event) -> bool {
        match e {
            Event::Hello(mons) => {
                if let Some(m) = mons.iter().find(|m| m.index == self.monitor) {
                    self.stream_workspace = Some(m.workspace);
                    if !m.layout.is_empty() {
                        self.current = m.layout.clone();
                    }
                    if let Some(r) = m.ratio {
                        self.params.ratio = r;
                    }
                    if let Some(c) = m.masters {
                        self.params.masters = c;
                    }
                    if let Some(c) = &m.column {
                        self.params.column = c.clone();
                    }
                }
                self.recount = true;
            }
            Event::Workspace {
                monitor,
                workspace,
                layout,
            } => {
                if monitor == self.monitor {
                    self.stream_workspace = Some(workspace);
                    if !layout.is_empty() {
                        self.current = layout;
                    }
                }
                self.recount = true;
            }
            Event::Layout {
                monitor,
                workspace,
                layout,
                ratio,
                masters,
                column,
            } => {
                if !self.mine(monitor, workspace) {
                    return false;
                }
                if !layout.is_empty() {
                    self.current = layout;
                }
                if let Some(r) = ratio {
                    self.params.ratio = r;
                }
                if let Some(c) = masters {
                    self.params.masters = c;
                }
                if let Some(c) = column {
                    self.params.column = c;
                }
            }
            Event::Window => self.recount = true,
            Event::Layouts(Ok(list)) => {
                if list == self.layouts {
                    return false;
                }
                crate::ipc::store_layouts(&list);
                let name = self.layouts.get(self.sel).map(|l| l.name.clone());
                self.layouts = list;
                self.error = None;
                self.sel = name
                    .and_then(|n| self.layouts.iter().position(|l| l.name == n))
                    .unwrap_or(0);
                if self.layouts.len() != self.resized_for {
                    self.resized_for = self.layouts.len();
                    let (w, h) = window_size(self.layouts.len(), self.aspect);
                    let s = look::scale();
                    self.want_size = Some((
                        look::px_at(w as i32, s) as u32,
                        look::px_at(h as i32, s) as u32,
                    ));
                }
                self.arrange();
            }
            Event::Layouts(Err(e)) => {
                if self.layouts.is_empty() {
                    self.error = Some(e);
                } else {
                    return false;
                }
            }
            Event::Failed(what, why) => {
                let windows = self.params.windows;
                self.params = Params {
                    windows,
                    ..self.confirmed.clone()
                };
                self.say(look::could_not(&what, &why), Tone::Error)
            }
            Event::Lost => return false,
        }
        true
    }

    /// Read the screens and windows again from the X server.
    fn recount_now(&mut self, x: &X) -> bool {
        let Some(a) = self.atoms.as_ref() else {
            return false;
        };
        let (screens, current) = xstate::read(&x.c, x.root, a);
        let screen = screens
            .iter()
            .position(|s| s.name == self.monitor_name)
            .or_else(|| screens.get(self.monitor).map(|_| self.monitor));
        let before = (
            self.desktop,
            self.params.windows,
            self.current.clone(),
            self.workspace,
        );
        if let Some(s) = screen.and_then(|i| screens.get(i)) {
            self.desktop = Some(s.desktop());
            self.workspace = s.active + 1;
            if !s.layout.is_empty() {
                self.current = s.layout.clone();
            }
        } else if screens.is_empty() {
            self.desktop = current;
        }
        if let Some(d) = self.desktop {
            self.params.windows = xstate::count_windows(&x.c, x.root, a, d, self.win);
        }
        before
            != (
                self.desktop,
                self.params.windows,
                self.current.clone(),
                self.workspace,
            )
    }

    fn sizes(f: &mut Frame) -> (Size, Size) {
        let s = look::scale();
        let base = f.theme.font_px.clamp(10.0, 15.0);
        (f.text.size(base * s), f.text.size((base - 1.5) * s))
    }

    fn paint_diagram(&self, f: &mut Frame, area: Rect, layout: &str, current: bool) {
        let p = f.theme.palette.clone();
        let bg = blend(p.background, p.surface, 0.4);
        f.cv.round_fill(area, px(4), bg);
        f.cv.round_frame(area, px(4), blend(p.border, p.background, 0.3), 1);
        let inner = area.inset(px(3));
        let cells = diagram::cells(layout, &self.params);
        let master = blend(p.panel, p.accent, if current { 0.7 } else { 0.45 });
        let stack = blend(p.panel, p.foreground, 0.12);
        let edge = blend(p.border, p.foreground, 0.2);
        let step = px(3).max(2);
        let gap = px(1).max(1);
        let a = (inner.x, inner.y, inner.w, inner.h);
        let mut offscreen = 0;
        for (i, c) in cells.iter().enumerate() {
            if c.kind == Kind::Offscreen {
                offscreen += 1;
                continue;
            }
            if c.kind == Kind::Behind {
                continue;
            }
            // Windows waiting behind this one peek out above it.
            let behind = cells[..i]
                .iter()
                .filter(|b| b.kind == Kind::Behind && same(b, c))
                .count() as i32;
            let (x, y, w, h) = diagram::to_px(c, a, gap);
            let shift = behind * step;
            for k in (1..=behind).rev() {
                let r = Rect::new(x + k * step, y + shift - k * step, w - shift, h - shift);
                f.cv.fill(r, blend(bg, stack, 0.6));
                f.cv.frame(r, edge, 1);
            }
            let r = Rect::new(x, y + shift, w - shift, h - shift);
            let fill = match c.kind {
                Kind::Master => master,
                Kind::Floating => blend(stack, p.accent, 0.25),
                _ => stack,
            };
            f.cv.fill(r, fill);
            let line = if c.kind == Kind::Floating {
                p.accent
            } else {
                edge
            };
            f.cv.frame(r, line, 1);
        }
        if offscreen > 0 {
            let (_, small) = Self::sizes(f);
            let t = format!("+{offscreen} >");
            let tw = f.text.width(&t, small);
            let r = Rect::new(
                inner.right() - tw - px(8),
                inner.bottom() - small.height - px(4),
                tw + px(6),
                small.height + px(2),
            );
            f.cv.fill(r, bg);
            f.text
                .draw(f.cv, r.x + px(3), r.y + px(1), &t, small, p.muted);
        }
    }

    fn paint_card(&self, f: &mut Frame, i: usize, r: Rect) {
        let l = &self.layouts[i];
        let current = l.name == self.current;
        let p = f.theme.palette.clone();
        look::card(f.cv, r, &p);
        if self.hover == Some(Hit::Card(i)) {
            f.cv.tint(r.inset(1), p.foreground, 14);
        }
        let pad = px(CARD_PAD);
        let dw = r.w - 2 * pad;
        let dh = px(diagram_h(CARD_W - 2 * CARD_PAD, self.aspect));
        let area = Rect::new(r.x + pad, r.y + pad, dw, dh);
        self.paint_diagram(f, area, &l.name, current);
        let (body, small) = Self::sizes(f);
        let mut y = area.bottom() + px(8);
        let x = r.x + pad;
        let mut label_w = dw;
        if current {
            let badge = "in use";
            let bw = f.text.width(badge, small) + px(10);
            let br = Rect::new(r.right() - pad - bw, y + px(1), bw, small.height + px(2));
            f.cv.round_fill(br, px(3), p.accent);
            f.text
                .draw(f.cv, br.x + px(5), br.y + px(1), badge, small, p.background);
            label_w -= bw + px(6);
        }
        let label = f.text.ellipsize(l.title(), body, label_w);
        f.text.draw(f.cv, x, y, &label, body, p.foreground);
        y += px(LINE);
        let key = if l.key.trim().is_empty() {
            "no key".to_string()
        } else {
            l.key.clone()
        };
        let key = f.text.ellipsize(&key, small, dw);
        f.text
            .draw(f.cv, x, y, &key, small, blend(p.muted, p.accent, 0.35));
        y += px(SMALL);
        let desc = f.text.ellipsize(&l.description, small, dw);
        f.text.draw(f.cv, x, y, &desc, small, p.muted);
        if i == self.sel {
            look::focus_ring(f.cv, r, &p);
        }
    }

    fn paint_controls(&self, f: &mut Frame) {
        let p = f.theme.palette.clone();
        let (body, _) = Self::sizes(f);
        let Some((first, _)) = self.ctls.first() else {
            return;
        };
        let y = first.y;
        let ty = y + (first.h - body.height) / 2;
        let label = |f: &mut Frame, x: i32, s: &str, c: u32| {
            f.text.draw(f.cv, x, ty, s, body, c);
        };
        label(f, px(PAD), "Master area", p.muted);
        let scroll = self.scroll_on();
        for (r, c) in &self.ctls {
            let (text, on, active) = match c {
                Ctl::RatioDown | Ctl::MasterDown => ("-", true, false),
                Ctl::RatioUp | Ctl::MasterUp => ("+", true, false),
                Ctl::Width(i) => {
                    let w = COLUMN_WIDTHS[*i as usize];
                    (w, scroll, scroll && self.params.column == w)
                }
            };
            let hover = self.hover == Some(Hit::Ctl(*c));
            let fill = if active {
                p.accent
            } else if hover && on {
                blend(p.surface, p.foreground, 0.12)
            } else {
                p.surface
            };
            f.cv.round_fill(*r, px(5), fill);
            f.cv.round_frame(*r, px(5), p.border, 1);
            let ink = if active {
                p.background
            } else if on {
                p.foreground
            } else {
                p.disabled
            };
            let tw = f.text.width(text, body);
            f.text.draw(f.cv, r.x + (r.w - tw) / 2, ty, text, body, ink);
        }
        // The values between the buttons, and the group labels.
        let at = |c: Ctl| self.ctls.iter().find(|(_, k)| *k == c).map(|(r, _)| *r);
        if let (Some(a), Some(b)) = (at(Ctl::RatioDown), at(Ctl::RatioUp)) {
            let v = format!("{:.0} %", self.params.ratio * 100.0);
            let tw = f.text.width(&v, body);
            label(f, a.right() + (b.x - a.right() - tw) / 2, &v, p.foreground);
            label(f, b.right() + px(16), "Masters", p.muted);
        }
        if let (Some(a), Some(b)) = (at(Ctl::MasterDown), at(Ctl::MasterUp)) {
            let v = self.params.masters.to_string();
            let tw = f.text.width(&v, body);
            label(f, a.right() + (b.x - a.right() - tw) / 2, &v, p.foreground);
            label(
                f,
                b.right() + px(16),
                "Columns",
                if scroll { p.muted } else { p.disabled },
            );
        }
    }

    fn paint_footer(&self, f: &mut Frame) {
        let p = f.theme.palette.clone();
        let (body, small) = Self::sizes(f);
        let y = self.h - px(PAD + FOOT_H) + px(6);
        let w = self.w - 2 * px(PAD);
        if let Some(l) = self.layouts.get(self.sel) {
            let line = if l.description.is_empty() {
                l.title().to_string()
            } else {
                format!("{}: {}", l.title(), l.description)
            };
            let line = f.text.ellipsize(&line, body, w);
            f.text.draw(f.cv, px(PAD), y, &line, body, p.foreground);
        }
        let hint =
            "Enter uses the layout and closes   Space or a click tries it   ? keys   Esc closes";
        let hint = f.text.ellipsize(hint, small, w);
        f.text
            .draw(f.cv, px(PAD), y + px(LINE), &hint, small, p.muted);
    }
}

fn same(a: &Cell, b: &Cell) -> bool {
    (a.x - b.x).abs() < 1e-4
        && (a.y - b.y).abs() < 1e-4
        && (a.w - b.w).abs() < 1e-4
        && (a.h - b.h).abs() < 1e-4
}

impl App for LayoutApp {
    fn paint(&mut self, f: &mut Frame) {
        let p = f.theme.palette.clone();
        let all = Rect::new(0, 0, self.w, self.h);
        f.cv.fill(all, p.background);
        let (body, _) = Self::sizes(f);
        let head = f
            .text
            .size((f.theme.font_px.clamp(10.0, 15.0) + 3.0) * look::scale());
        let hy = px(PAD) + (px(HEAD_H) - head.height) / 2 - px(4);
        f.text
            .draw(f.cv, px(PAD), hy, "Layouts", head, p.foreground);
        let n = self.params.windows.clamp(1, diagram::MAX_WINDOWS);
        let count = match self.params.windows {
            0 => "no windows".to_string(),
            1 => "1 window".to_string(),
            k => format!("{k} windows"),
        };
        let shown = if self.params.windows > diagram::MAX_WINDOWS {
            format!(" (showing {n})")
        } else {
            String::new()
        };
        let info = if self.monitor_name.is_empty() {
            format!("Workspace {}, {count}{shown}", self.workspace)
        } else {
            format!(
                "Workspace {} on {}, {count}{shown}",
                self.workspace, self.monitor_name
            )
        };
        let iw = f.text.width(&info, body);
        f.text.draw(
            f.cv,
            self.w - px(PAD) - iw,
            hy + head.ascent - body.ascent,
            &info,
            body,
            p.muted,
        );
        if self.layouts.is_empty() {
            let area = Rect::new(0, px(PAD + HEAD_H), self.w, self.h - px(PAD + HEAD_H));
            let why = self
                .error
                .clone()
                .unwrap_or_else(|| "waiting for the window manager".into());
            look::empty_state(
                f,
                area,
                &look::could_not("list the layouts", &why),
                Some("NIRULAYOUT needs NIRUWM 0.43 or later. Esc closes."),
            );
        } else {
            for i in 0..self.cards.len().min(self.layouts.len()) {
                let r = self.cards[i];
                if f.cv.sees(&r.inset(-px(6))) {
                    self.paint_card(f, i, r);
                }
            }
            self.paint_controls(f);
            self.paint_footer(f);
        }
        if let Some((msg, tone, _)) = &self.status {
            look::toast(f, all, msg, *tone);
        }
        self.help.paint(f, all, "NIRULAYOUT", &self.keys);
    }

    fn dirty(&mut self, _out: &mut Vec<Rect>) {}

    fn resize(&mut self, w: i32, h: i32) {
        self.w = w;
        self.h = h;
        self.arrange();
    }

    fn prepare(&mut self, _text: &mut Text, _theme: &Theme) {}

    fn key(&mut self, k: &KeyEv) -> Redraw {
        if self.help.key(k) {
            return Redraw::Full;
        }
        match self.keys.lookup(k) {
            Some(a) => self.act(a),
            None => Redraw::None,
        }
    }

    fn mouse(&mut self, m: Mouse) -> Redraw {
        if self.help.mouse(m) {
            return Redraw::Full;
        }
        match m {
            Mouse::Motion { x, y } => {
                let h = self.hit(x, y);
                if h != self.hover {
                    self.hover = h;
                    return Redraw::Full;
                }
                Redraw::None
            }
            Mouse::Leave => {
                if self.hover.take().is_some() {
                    return Redraw::Full;
                }
                Redraw::None
            }
            Mouse::Press { x, y, button: 1 } => match self.hit(x, y) {
                Some(Hit::Card(i)) => {
                    self.sel = i;
                    self.apply(false)
                }
                Some(Hit::Ctl(c)) => self.control(c),
                None => Redraw::None,
            },
            Mouse::Press { button: 4, .. } => self.act(K::Left),
            Mouse::Press { button: 5, .. } => self.act(K::Right),
            Mouse::Press { .. } => Redraw::None,
        }
    }

    fn poll(&mut self) -> Redraw {
        let mut changed = false;
        for e in self.feed.drain() {
            changed |= self.event(e);
        }
        if changed {
            Redraw::Full
        } else {
            Redraw::None
        }
    }

    fn next_tick(&self) -> Option<Instant> {
        self.status.as_ref().map(|s| s.2)
    }

    fn tick(&mut self) -> Redraw {
        if self.status.as_ref().is_some_and(|s| s.2 <= Instant::now()) {
            self.status = None;
            return Redraw::Full;
        }
        Redraw::None
    }

    fn visible(&mut self, _v: bool) {}

    fn title(&self) -> &str {
        "NIRULAYOUT"
    }

    fn wants_quit(&self) -> bool {
        self.quit
    }

    fn take_geometry(&mut self) -> Option<nirukit::shell::Geometry> {
        self.want_size.take().map(|(w, h)| (None, w, h))
    }

    fn quit(&mut self) {
        self.feed.stop();
    }

    fn request(&mut self, what: &str) -> Redraw {
        // A second start (the key pressed again) closes the window.
        if what == "toggle" {
            self.quit = true;
        }
        Redraw::None
    }

    fn logical_size(&self) -> bool {
        true
    }

    fn opened(&mut self, x: &mut X) {
        self.win = x.win;
        self.atoms = xstate::Atoms::new(&x.c);
        // A dialog: NIRUWM floats it where it asked to be (centred on the
        // focused screen) instead of tiling it.
        let ty = x.atom("_NET_WM_WINDOW_TYPE");
        let dialog = x.atom("_NET_WM_WINDOW_TYPE_DIALOG");
        let _ =
            x.c.change_property32(PropMode::REPLACE, x.win, ty, AtomEnum::ATOM, &[dialog]);
        self.arrange();
    }

    fn event(&mut self, x: &mut X, ev: &XEvent) -> Option<Redraw> {
        if let XEvent::PropertyNotify(e) = ev {
            if e.window == x.root && self.atoms.as_ref().is_some_and(|a| a.watched(e.atom)) {
                self.recount = true;
            }
        }
        None
    }

    fn update(&mut self, x: &mut X) -> Redraw {
        if !std::mem::take(&mut self.recount) {
            return Redraw::None;
        }
        if self.recount_now(x) {
            Redraw::Full
        } else {
            Redraw::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_grows_with_the_layout_list() {
        assert_eq!(columns(3), 3);
        assert_eq!(columns(8), 4);
        assert_eq!(columns(12), 5);
        let (w4, h4) = window_size(4, 16.0 / 9.0);
        let (w12, h12) = window_size(12, 16.0 / 9.0);
        assert!(w12 > w4 && h12 > h4);
        // Even one layout leaves room for the controls.
        assert!(window_size(1, 16.0 / 9.0).0 >= window_size(3, 16.0 / 9.0).0);
        // A portrait screen gets taller diagrams, never absurd ones.
        assert!(diagram_h(168, 0.5) <= 126);
        assert!(diagram_h(168, 32.0 / 9.0) >= 42);
    }
}
