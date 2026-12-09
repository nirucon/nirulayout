//! NIRULAYOUT's keys: one table for what a key does and for the help
//! overlay (`?`, `F1`), so the two cannot drift apart. The suite's
//! standard keys come first. Every key works on the Swedish layout: `+`
//! and `-` are keys of their own there, and `=` stays for US keyboards.
use nirukit::keys::{Keymap, Standard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum K {
    Help,
    Close,
    Quit,
    Left,
    Right,
    Up,
    Down,
    First,
    Last,
    /// Use the selected layout and close.
    Apply,
    /// Use the selected layout and stay open.
    Try,
    RatioDown,
    RatioUp,
    MasterDown,
    MasterUp,
    /// A scroll column width preset (index into `diagram::COLUMN_WIDTHS`).
    Width(u8),
    WidthNext,
}

pub fn table() -> Keymap<K> {
    Keymap::new()
        .standard(Standard {
            help: K::Help,
            close: K::Close,
            quit: Some(K::Quit),
            close_window: None,
            find: None,
        })
        .section("Layouts")
        .bind("Left, h", K::Left, "Select the layout to the left")
        .bind("Right, l, Tab", K::Right, "Select the layout to the right")
        .bind("Up, k", K::Up, "Select the layout above")
        .bind("Down, j", K::Down, "Select the layout below")
        .bind("~Shift+Tab", K::Left, "")
        .bind("Home", K::First, "The first layout")
        .bind("End", K::Last, "The last layout")
        .bind(
            "Enter, ~KP_Enter",
            K::Apply,
            "Use the layout on this workspace and close",
        )
        .bind(
            "Space",
            K::Try,
            "Use the layout and keep the window open (a click does the same)",
        )
        .section("Master area")
        .bind("-", K::RatioDown, "Make the master area narrower")
        .bind("+, ~=", K::RatioUp, "Make the master area wider")
        .bind("d", K::MasterDown, "One window fewer in the master area")
        .bind("i", K::MasterUp, "One window more in the master area")
        .section("Scroll columns")
        .bind("1", K::Width(0), "Column width 1/3")
        .bind("2", K::Width(1), "Column width 1/2")
        .bind("3", K::Width(2), "Column width 2/3")
        .bind("4", K::Width(3), "Full width columns")
        .bind("w", K::WidthNext, "The next column width")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirukit::shell::KeyEv;

    fn ev(sym: u32, ch: Option<char>, shift: bool) -> KeyEv {
        KeyEv {
            sym,
            ctrl: false,
            shift,
            alt: false,
            logo: false,
            base: ch.map_or(sym, |c| c as u32),
            ch,
        }
    }

    #[test]
    fn the_key_table_is_sound() {
        let t = table();
        assert!(t.problems().is_empty(), "{:?}", t.problems());
        assert_eq!(t.keys_for(K::Help), "?, F1");
        assert_eq!(t.keys_for(K::Close), "Esc");
        assert_eq!(t.keys_for(K::Quit), "Ctrl+Q, Ctrl+W");
    }

    #[test]
    fn keys_reach_their_actions() {
        let t = table();
        assert_eq!(t.lookup(&ev(0xff1b, None, false)), Some(K::Close));
        assert_eq!(t.lookup(&ev(0xff0d, None, false)), Some(K::Apply));
        assert_eq!(t.lookup(&ev(0x20, Some(' '), false)), Some(K::Try));
        assert_eq!(t.lookup(&ev(0x68, Some('h'), false)), Some(K::Left));
        assert_eq!(t.lookup(&ev(0x6a, Some('j'), false)), Some(K::Down));
        assert_eq!(t.lookup(&ev(0xff53, None, false)), Some(K::Right));
        // `+` is its own key on the Swedish layout, Shift+= on a US one.
        assert_eq!(t.lookup(&ev(0x2b, Some('+'), false)), Some(K::RatioUp));
        assert_eq!(t.lookup(&ev(0x2b, Some('+'), true)), Some(K::RatioUp));
        assert_eq!(t.lookup(&ev(0x3d, Some('='), false)), Some(K::RatioUp));
        assert_eq!(t.lookup(&ev(0x2d, Some('-'), false)), Some(K::RatioDown));
        assert_eq!(t.lookup(&ev(0x33, Some('3'), false)), Some(K::Width(2)));
        assert_eq!(t.lookup(&ev(0xfe20, None, true)), Some(K::Left));
        // `?` is Shift++ on the Swedish layout.
        assert_eq!(t.lookup(&ev(0x3f, Some('?'), true)), Some(K::Help));
    }
}
