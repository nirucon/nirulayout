//! The window icon: a tiled screen in the theme's colours (master in the
//! accent colour, two stack windows), drawn at three sizes.
use nirukit::shell::Icons;
use nirukit::theme::{blend, Palette};

fn argb(c: u32) -> u32 {
    0xff00_0000 | (c & 0x00ff_ffff)
}

/// One icon of `n` by `n` pixels.
pub fn draw(p: &Palette, n: u32) -> Vec<u32> {
    let n = n as i32;
    let mut px = vec![0u32; (n * n) as usize];
    let edge = (n / 16).max(1);
    let gap = (n / 16).max(1);
    let bg = argb(p.background);
    let frame = argb(blend(p.border, p.foreground, 0.35));
    let master = argb(p.accent);
    let stack = argb(blend(p.panel, p.foreground, 0.35));
    let split = n * 11 / 20;
    let mid = n / 2;
    for y in 0..n {
        for x in 0..n {
            let border = x < edge || y < edge || x >= n - edge || y >= n - edge;
            let c = if border {
                frame
            } else {
                let (ix, iy) = (x - edge, y - edge);
                let inner = n - 2 * edge;
                let s = split - edge;
                let m = mid - edge;
                if ix < gap || iy < gap || ix >= inner - gap || iy >= inner - gap {
                    bg
                } else if ix < s - gap / 2 {
                    master
                } else if ix < s + gap - gap / 2 || (iy >= m - gap / 2 && iy < m + gap - gap / 2) {
                    bg
                } else {
                    stack
                }
            };
            px[(y * n + x) as usize] = c;
        }
    }
    px
}

pub fn icons(p: &Palette) -> Icons {
    [16u32, 32, 64]
        .iter()
        .map(|&n| (n, n, draw(p, n)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_have_their_sizes_and_the_accent() {
        let p = nirukit::theme::load_from(std::path::Path::new("/nonexistent"), None).palette;
        for (w, h, px) in icons(&p) {
            assert_eq!(px.len(), (w * h) as usize);
            assert!(px.iter().all(|c| c >> 24 == 0xff));
            assert!(px.contains(&argb(p.accent)));
        }
    }
}
