//! The figures of the screens: the icons, the crown and the keys.

use crate::letter::{cap_height, Face, Align, Text};
use crate::canvas::{Canvas, Color, Figure, Paint};
use std::collections::HashMap;
use std::sync::OnceLock;

/// A centered letter with this cap height.
fn letter(height_px: f32, face: Face, color: Color) -> Text {
    Text { size: height_px / cap_height(face), face, color, side: Align::Middle, gap: 0.0, outline: 0.0, edge: (0, 0, 0) }
}

/// The figures in core/assets/figures.bin (tools/free_art.py), by name.
pub fn figure(name: &str) -> &'static Figure {
    static FIGURES: OnceLock<HashMap<String, Figure>> = OnceLock::new();
    let f = FIGURES.get_or_init(|| {
        let d = crate::art::read_from("figures", include_bytes!("../assets/figures.bin"));
        let n = |p: usize, q: usize| d[p..p + q].iter().rev().fold(0usize, |v, b| v << 8 | *b as usize);
        let (mut map, mut p) = (HashMap::new(), 2);
        for _ in 0..n(0, 2) {
            let q = d[p] as usize;
            let name = String::from_utf8_lossy(&d[p + 1..p + 1 + q]).into_owned();
            p += 1 + q;
            let (w, h, size) = (n(p, 2), n(p + 2, 2), n(p + 4, 4));
            map.insert(name, Figure { w, h, px: open(&d[p + 8..p + 8 + size], w * h) });
            p += 8 + size;
        }
        map
    });
    f.get(name).unwrap_or_else(|| panic!("figure {name}"))
}

/// Unpacks the pixels stored in QOI format, without the header.
fn open(d: &[u8], how_many: usize) -> Vec<u8> {
    let mut px = Vec::with_capacity(how_many * 4);
    let (mut seen, mut c) = ([[0u8; 4]; 64], [0u8, 0, 0, 255]);
    let mut p = 0;
    while px.len() < how_many * 4 {
        let b = d[p];
        p += 1;
        let mut times = 1;
        match b {
            0xFE => {
                c[..3].copy_from_slice(&d[p..p + 3]);
                p += 3;
            }
            0xFF => {
                c.copy_from_slice(&d[p..p + 4]);
                p += 4;
            }
            _ => match b >> 6 {
                0 => c = seen[b as usize],
                1 => {
                    for (i, v) in c[..3].iter_mut().enumerate() {
                        *v = v.wrapping_add(b >> (4 - 2 * i) & 3).wrapping_sub(2);
                    }
                }
                2 => {
                    let (g, o) = ((b & 63).wrapping_sub(32), d[p]);
                    p += 1;
                    c[0] = c[0].wrapping_add(g).wrapping_sub(8).wrapping_add(o >> 4);
                    c[1] = c[1].wrapping_add(g);
                    c[2] = c[2].wrapping_add(g).wrapping_sub(8).wrapping_add(o & 15);
                }
                _ => times = (b & 63) as usize + 1,
            },
        }
        seen[(c[0] as usize * 3 + c[1] as usize * 5 + c[2] as usize * 7 + c[3] as usize * 11) % 64] = c;
        for _ in 0..times {
            px.extend(c);
        }
    }
    px
}

/// The symbol of the mod: a crown, as in graffiti. `r` is about half of its width.
pub fn crown(t: &mut Canvas, cx: f32, cy: f32, r: f32, color: Color) {
    let at = |(x, y): (f32, f32)| (cx + x * r, cy + y * r);
    // One path for everything: a translucent crown must not add up where the pieces touch.
    let mut path = crate::canvas::Contour::default();
    let e = t.scale;
    let scaled = |p: (f32, f32)| (p.0 * e, p.1 * e);
    path.polygon(&BODY.map(at).map(scaled));
    path.polygon(&BASE.map(at).map(scaled));
    for tip in TIPS.map(at).map(scaled) {
        let d = 0.13 * r * e;
        path.rounded(tip.0 - d, tip.1 - d, 2.0 * d, 2.0 * d, d, false);
    }
    t.paint(&mut path, &Paint::Solid(color));
}
const BODY: [(f32, f32); 7] = [(-0.86, -0.34), (-0.42, 0.06), (0.0, -0.62), (0.42, 0.06), (0.86, -0.34), (0.66, 0.42), (-0.66, 0.42)];
const BASE: [(f32, f32); 4] = [(-0.66, 0.54), (0.66, 0.54), (0.66, 0.72), (-0.66, 0.72)];
/// The balls on the tips, apart from the body.
const TIPS: [(f32, f32); 3] = [(-0.90, -0.60), (0.0, -0.88), (0.90, -0.60)];

struct Key {
    gray: Vec<u8>,
    alpha: Vec<u8>,
}

const SIDE: usize = 64;

fn keys() -> &'static HashMap<u8, Key> {
    static KEYS: OnceLock<HashMap<u8, Key>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let d = crate::art::read_from("keys", include_bytes!("../assets/keys.bin"));
        let mut map = HashMap::new();
        let mut p = 2;
        for _ in 0..u16::from_le_bytes([d[0], d[1]]) {
            let (number, n) = (d[p], u16::from_le_bytes([d[p + 1], d[p + 2]]) as usize);
            p += 3;
            let mut data = Vec::with_capacity(SIDE * SIDE * 2);
            for pair in d[p..p + n].chunks(2) {
                data.extend(std::iter::repeat(pair[1]).take(pair[0] as usize));
            }
            p += n;
            let alpha = data.split_off(SIDE * SIDE);
            map.insert(number, Key { gray: data, alpha });
        }
        map
    })
}

pub fn has_key(number: u8) -> bool {
    keys().contains_key(&number)
}

/// A button to press: the player's key or the one on the pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hint {
    Key(u8),
    /// "A", "B", "LB"... and, on a PlayStation pad, "cross", "circle", "square" and "triangle".
    Pad(&'static str),
}

/// The lines of a PlayStation button, in parts of the button and from its center.
fn shape(name: &str) -> &'static [&'static [(f32, f32)]] {
    match name {
        "cross" => &[&[(-0.19, -0.19), (0.19, 0.19)], &[(0.19, -0.19), (-0.19, 0.19)]],
        "square" => &[&[(-0.19, -0.19), (0.19, -0.19), (0.19, 0.19), (-0.19, 0.19), (-0.19, -0.19)]],
        "triangle" => &[&[(0.0, -0.26), (0.24, 0.15), (-0.24, 0.15), (0.0, -0.26)]],
        _ => &[],
    }
}
/// How thick those lines are.
const STROKE: f32 = 0.085;

/// Draws the button in a square and returns the width used. What cannot be pressed now is dimmed.
pub fn button(t: &mut Canvas, d: Hint, x: f32, y: f32, side: f32, can: bool) -> f32 {
    let brightness = if can { 1.0 } else { 103.0 / 249.0 };
    match d {
        Hint::Key(n) => {
            if let Some(k) = keys().get(&n) {
                t.paste(&k.gray, &k.alpha, SIDE, x, y, side, brightness);
            }
            side
        }
        Hint::Pad(name) => {
            let tone = (249.0 * brightness) as u8;
            let (dark, light) = ((17, 17, 17, 1.0), (tone, tone, tone, 1.0));
            // The light part takes 28 of 30, as in the game's frames; the dark outline stays outside.
            let d = side * 28.0 / 30.0;
            let shape = shape(name);
            let is_word = shape.is_empty() && name != "circle" && name.chars().count() > 1;
            let (w, h) = (d, if is_word { d * 0.72 } else { d });
            let (bx, by) = (x + (side - w) / 2.0, y + (side - h) / 2.0);
            t.rounded(bx - 1.5, by - 1.5, w + 3.0, h + 3.0, h / 2.0 + 1.5, dark);
            t.rounded(bx, by, w, h, h / 2.0, light);
            let at = |(px, py): (f32, f32)| (bx + w / 2.0 + px * d, by + h / 2.0 + py * d);
            if name == "circle" {
                let r = d * 0.25;
                let [cx, cy] = [bx + w / 2.0, by + h / 2.0];
                t.frame_box(cx - r, cy - r, 2.0 * r, 2.0 * r, r, d * STROKE, dark);
            }
            for line in shape {
                t.risk(&line.iter().copied().map(at).collect::<Vec<_>>(), d * STROKE, dark);
                // The corners are round, like the ends of the lines.
                line.iter().for_each(|p| t.circle(at(*p).0, at(*p).1, d * STROKE / 2.0, dark));
            }
            if name == "circle" || !shape.is_empty() {
                return side;
            }
            let height_px = h * if is_word { 0.46 } else { 0.5 };
            t.text(name, x + side / 2.0, y + (side - height_px) / 2.0, letter(height_px, Face::Heavy, dark));
            side
        }
    }
}

/// The app icon on the phone's home screen, round like the game's own: 128 x 128.
pub fn app_icon() -> Canvas {
    let mut t = Canvas::new(128.0, 128.0, 1.0);
    t.circle(64.0, 64.0, 64.0, (24, 10, 34, 1.0));
    t.tone(3.0, 3.0, 122.0, 122.0, 61.0, &Paint::Downward((255, 92, 170, 1.0), (122, 40, 190, 1.0)));
    crown(&mut t, 64.0, 69.0, 42.0, (255, 255, 255, 1.0));
    t
}

/// The icon of the places of the gang on the map: the dark of the game's own figures, to go on the plate of its houses.
pub fn map_icon() -> Canvas {
    let mut t = Canvas::new(128.0, 128.0, 1.0);
    crown(&mut t, 64.0, 69.0, 56.0, (16, 16, 16, 1.0));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_icon_is_a_dark_crown_on_nothing() {
        let t = map_icon();
        let p = |x: usize, y: usize| <[u8; 4]>::try_from(&t.px[(y * 128 + x) * 4..][..4]).unwrap();
        // The plate of the game shows through everything that is not the crown.
        assert_eq!((t.w, t.h, p(0, 0)), (128, 128, [0; 4]));
        assert!(t.px.chunks(4).all(|c| c[3] == 0 || c[..3] == [16; 3]), "only the dark of the game's own figures");
        assert!((0..128).all(|i| [p(i, 0), p(i, 127), p(0, i), p(127, i)].iter().all(|c| c[3] == 0)), "nothing touches the edge");
        let wide = (0..128).filter(|x| p(*x, 80)[3] > 128).count();
        assert!((72..100).contains(&wide), "the body takes the middle of the plate: {wide}");
    }

    #[test]
    fn a_translucent_crown_has_one_strength() {
        let mut t = Canvas::new(200.0, 200.0, 1.0);
        crown(&mut t, 100.0, 100.0, 90.0, (255, 255, 255, 0.5));
        let most = t.px.chunks(4).map(|p| p[3]).max().unwrap();
        assert!((126..=129).contains(&most), "{most}");
    }

    #[test]
    fn every_figure_of_the_screens_opens_whole() {
        for n in ["back", "padlock", "buckme", "wallet", "done", "locked", "no_money", "arrow"] {
            let f = figure(n);
            assert_eq!(f.px.len(), f.w * f.h * 4, "{n}");
            assert!(f.px.chunks(4).any(|p| p[3] > 240), "{n} is empty");
        }
    }
}
