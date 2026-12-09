//! What the X server already says about the desktop: the screens NIRUWM
//! publishes in `_NIRUWM_MONITORS`, the focused workspace and the windows
//! on it. Read at the start (to place the window on the focused screen
//! before it exists) and again when those properties change, with no child
//! process.
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, Window};
use x11rb::rust_connection::RustConnection;

/// One screen as `_NIRUWM_MONITORS` describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// The global desktop number of its first workspace.
    pub start: u32,
    pub count: u32,
    /// The workspace it shows, from 0.
    pub active: u32,
    pub layout: String,
}

impl Screen {
    /// The global desktop number of the workspace it shows.
    pub fn desktop(&self) -> u32 {
        self.start + self.active
    }
}

/// `_NIRUWM_MONITORS`: one tab-separated line per screen (name, x, y,
/// width, first desktop, workspace count, active, layout, height); the
/// last two may be missing.
pub fn parse_screens(text: &str) -> Vec<Screen> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 7 {
                return None;
            }
            Some(Screen {
                name: f[0].to_string(),
                x: f[1].trim().parse().ok()?,
                y: f[2].trim().parse().ok()?,
                width: f[3].trim().parse().ok()?,
                start: f[4].trim().parse().ok()?,
                count: f[5].trim().parse().ok()?,
                active: f[6].trim().parse().ok()?,
                // "scroll 2": the name, then details of the layout.
                layout: f
                    .get(7)
                    .and_then(|s| s.split_whitespace().next())
                    .unwrap_or_default()
                    .to_string(),
                height: f.get(8).and_then(|s| s.trim().parse().ok()).unwrap_or(0),
            })
        })
        .collect()
}

/// The index of the screen showing `desktop`, else the one that holds it,
/// else the first.
pub fn focused(screens: &[Screen], desktop: Option<u32>) -> usize {
    let Some(d) = desktop else { return 0 };
    screens
        .iter()
        .position(|s| s.desktop() == d)
        .or_else(|| {
            screens
                .iter()
                .position(|s| d >= s.start && d < s.start + s.count)
        })
        .unwrap_or(0)
}

pub struct Atoms {
    pub monitors: Atom,
    pub current: Atom,
    pub clients: Atom,
    pub desktop: Atom,
    pub state: Atom,
    pub hidden: Atom,
}

impl Atoms {
    pub fn new(c: &RustConnection) -> Option<Self> {
        let names = [
            "_NIRUWM_MONITORS",
            "_NET_CURRENT_DESKTOP",
            "_NET_CLIENT_LIST",
            "_NET_WM_DESKTOP",
            "_NET_WM_STATE",
            "_NET_WM_STATE_HIDDEN",
        ];
        let cookies: Vec<_> = names
            .iter()
            .map(|n| c.intern_atom(false, n.as_bytes()).ok())
            .collect();
        let mut a = [0u32; 6];
        for (i, ck) in cookies.into_iter().enumerate() {
            a[i] = ck?.reply().ok()?.atom;
        }
        Some(Atoms {
            monitors: a[0],
            current: a[1],
            clients: a[2],
            desktop: a[3],
            state: a[4],
            hidden: a[5],
        })
    }

    /// The properties whose change can change what the window shows.
    pub fn watched(&self, atom: Atom) -> bool {
        atom == self.monitors || atom == self.current || atom == self.clients
    }
}

fn u32s(c: &RustConnection, w: Window, prop: Atom, ty: AtomEnum) -> Vec<u32> {
    c.get_property(false, w, prop, ty, 0, 4096)
        .ok()
        .and_then(|ck| ck.reply().ok())
        .and_then(|r| r.value32().map(|v| v.collect()))
        .unwrap_or_default()
}

/// The screens, the focused desktop and the screen showing it.
pub fn read(c: &RustConnection, root: Window, a: &Atoms) -> (Vec<Screen>, Option<u32>) {
    let mons = c
        .get_property(false, root, a.monitors, AtomEnum::ANY, 0, 16384)
        .ok()
        .and_then(|ck| ck.reply().ok())
        .map(|r| String::from_utf8_lossy(&r.value).into_owned())
        .unwrap_or_default();
    let current = u32s(c, root, a.current, AtomEnum::ANY).first().copied();
    (parse_screens(&mons), current)
}

/// Windows on global desktop `desktop`, other than `skip` (this window)
/// and hidden ones. All requests go out before the first answer is read.
pub fn count_windows(
    c: &RustConnection,
    root: Window,
    a: &Atoms,
    desktop: u32,
    skip: Window,
) -> usize {
    let clients = u32s(c, root, a.clients, AtomEnum::ANY);
    let asks: Vec<_> = clients
        .iter()
        .filter(|&&w| w != skip)
        .map(|&w| {
            (
                c.get_property(false, w, a.desktop, AtomEnum::ANY, 0, 1)
                    .ok(),
                c.get_property(false, w, a.state, AtomEnum::ANY, 0, 32).ok(),
            )
        })
        .collect();
    asks.into_iter()
        .map(|(d, s)| {
            let on = d
                .and_then(|ck| ck.reply().ok())
                .and_then(|r| r.value32().and_then(|mut v| v.next()))
                .is_some_and(|v| v == desktop);
            let hidden = s
                .and_then(|ck| ck.reply().ok())
                .and_then(|r| r.value32().map(|mut v| v.any(|x| x == a.hidden)))
                .unwrap_or(false);
            on && !hidden
        })
        .filter(|&counted| counted)
        .count()
}

/// The size of the X screen, when `_NIRUWM_MONITORS` is missing.
pub fn root_size(c: &RustConnection, screen: usize) -> (i32, i32) {
    let s = &c.setup().roots[screen];
    (s.width_in_pixels as i32, s.height_in_pixels as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_parse() {
        let s = parse_screens(
            "DP-1\t0\t0\t2560\t0\t9\t2\ttile\t1440\nHDMI-1\t2560\t0\t1920\t9\t9\t0\tscroll 2\t1080\nbad line\n",
        );
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].desktop(), 2);
        assert_eq!(s[1].desktop(), 9);
        assert_eq!(s[1].layout, "scroll");
        assert_eq!(s[1].height, 1080);
        // The older form without layout and height.
        let old = parse_screens("eDP-1\t0\t0\t1920\t0\t9\t0");
        assert_eq!(old[0].layout, "");
        assert_eq!(old[0].height, 0);
        assert_eq!(focused(&s, Some(9)), 1);
        assert_eq!(focused(&s, Some(2)), 0);
        // A desktop the screen holds but does not show.
        assert_eq!(focused(&s, Some(12)), 1);
        assert_eq!(focused(&s, None), 0);
        assert_eq!(focused(&[], Some(3)), 0);
    }
}
