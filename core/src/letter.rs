//! The letters of the screens, painted from their outlines (tools/free_art.py).

use crate::canvas::{Canvas, Color, Contour, Paint};
use crate::lang::{lang, Lang};
use std::collections::HashMap;
use std::sync::OnceLock;

const EM_UNITS: f32 = 20480.0;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Face {
    Normal,
    Bold,
    Narrow,
    Heavy,
    /// The ones of the phone's crypto app.
    Robin,
    RobinStrong,
    /// The one of the prices (pricedown).
    Price,
    /// The one of the panel's numbers: every digit has the same width. What it lacks comes from the narrow one, as in
    /// the game.
    Fixed,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Middle,
    Right,
}

#[derive(Clone)]
struct Glyph {
    advance: f32,
    /// Kind of step (0 move, 1 line, 2 curve) and its numbers.
    steps: Vec<(u8, [f32; 4])>,
}

type Letters = HashMap<char, Glyph>;

/// The faces of a file written by tools/free_art.py.
fn read_faces(d: &[u8]) -> Vec<Letters> {
    let mut q = 2;
    let u = |q: &mut usize| {
        *q += 2;
        i16::from_le_bytes([d[*q - 2], d[*q - 1]])
    };
    (0..d[0])
        .map(|_| {
            let (_up, _down, count_of) = (u(&mut q), u(&mut q), u(&mut q) as u16);
            (0..count_of)
                .map(|_| {
                    let code = u(&mut q) as u16;
                    let advance = u(&mut q) as f32 / EM_UNITS;
                    let steps = (0..u(&mut q) as u16)
                        .map(|_| {
                            let kind = d[q];
                            q += 1;
                            let mut v = [0.0; 4];
                            for v in v.iter_mut().take(if kind == 2 { 4 } else { 2 }) {
                                *v = u(&mut q) as f32 / EM_UNITS;
                            }
                            (kind, v)
                        })
                        .collect();
                    (char::from_u32(code as u32).unwrap_or('?'), Glyph { advance, steps })
                })
                .collect()
        })
        .collect()
}

fn fonts() -> &'static Vec<Letters> {
    static FONTS: OnceLock<Vec<Letters>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut loaded = read_faces(include_bytes!("../assets/letters.bin"));
        if let Some(outside) = crate::art::from_outside("letters") {
            loaded.iter_mut().zip(read_faces(&outside)).for_each(|(own, other)| own.extend(other));
        }
        let (others, fixed) = loaded.split_at_mut(Face::Fixed as usize);
        for (c, d) in fixed[0].iter_mut().filter(|(_, d)| d.steps.is_empty()) {
            d.clone_from(&others[Face::Narrow as usize][c]);
        }
        loaded
    })
}

/// What no face above has: Cyrillic in four faces, then Japanese, Korean and Chinese in two weights each. The same
/// character has a different drawing in each Asian language, so the one of the current language comes first.
fn spare(face: Face, c: char) -> Option<&'static Glyph> {
    static SPARE: OnceLock<Vec<Letters>> = OnceLock::new();
    let faces = SPARE.get_or_init(|| read_faces(include_bytes!("../assets/spare.bin")));
    let cyrillic = match face {
        Face::Normal | Face::Robin => 0,
        Face::Bold | Face::RobinStrong => 1,
        Face::Narrow | Face::Fixed => 2,
        Face::Heavy | Face::Price => 3,
    };
    let own = match lang() {
        Lang::Japanese => Some(4),
        Lang::Korean => Some(6),
        Lang::TraditionalChinese => Some(8),
        Lang::SimplifiedChinese => Some(10),
        _ => None,
    };
    own.map(|i| i + (cyrillic > 0) as usize).into_iter().chain([cyrillic]).find_map(|i| faces[i].get(&c))
}

fn glyph(face: Face, c: char) -> &'static Glyph {
    let f = &fonts()[face as usize];
    f.get(&c).or_else(|| spare(face, c)).unwrap_or_else(|| &f[&'?'])
}

/// Cap height relative to the size, measured on the H of each face.
pub fn cap_height(face: Face) -> f32 {
    static HEIGHTS: OnceLock<Vec<f32>> = OnceLock::new();
    HEIGHTS.get_or_init(|| {
        fonts().iter()
            .map(|f| f[&'H'].steps.iter().map(|(kind, v)| -if *kind == 2 { v[3] } else { v[1] }).fold(0.0, f32::max))
            .collect()
    })[face as usize]
}

pub fn measure(text: &str, text_size: f32, face: Face, gap: f32) -> f32 {
    let n = text.chars().count();
    text.chars().map(|c| glyph(face, c).advance).sum::<f32>() * text_size + gap * n.saturating_sub(1) as f32
}

#[cfg(test)]
thread_local! {
    /// The texts this thread cut: the tests look for the ones a translation made too long.
    pub static CUTS: std::cell::RefCell<std::collections::BTreeSet<String>> = Default::default();
}

/// Cuts text that does not fit and adds an ellipsis.
pub fn fit(text: &str, text_size: f32, face: Face, gap: f32, width: f32) -> String {
    if measure(text, text_size, face, gap) <= width {
        return text.to_string();
    }
    let mut t: Vec<char> = text.chars().collect();
    while t.pop().is_some() {
        let s = t.iter().collect::<String>().trim_end().to_string() + "…";
        if measure(&s, text_size, face, gap) <= width {
            #[cfg(test)]
            CUTS.with(|c| c.borrow_mut().insert(text.to_string()));
            return s;
        }
    }
    String::new()
}

/// The parts of a text that cannot be broken, and if there is a space before each one. Chinese and Japanese can break
/// between any two characters, except where a sign would start or end the line.
fn pieces(text: &str) -> Vec<(bool, String)> {
    const NOT_FIRST: &str = "、。，：；！？）」』”’…%ー々っゃゅょッャュョァィゥェォ";
    const NOT_LAST: &str = "「『（“‘$";
    let asian = |c: char| matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x9FFF | 0xFF00..=0xFFEF);
    let (mut out, mut before): (Vec<(bool, String)>, char) = (Vec::new(), ' ');
    for c in text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }) {
        let together = NOT_FIRST.contains(c) || NOT_LAST.contains(before) || !(asian(c) || asian(before));
        match out.last_mut() {
            _ if c == ' ' => {}
            Some((_, piece)) if before != ' ' && together => piece.push(c),
            _ => out.push((before == ' ', c.to_string())),
        }
        before = c;
    }
    out
}

/// Wraps into lines by width.
pub fn wrap(text: &str, text_size: f32, face: Face, width: f32) -> Vec<String> {
    let mut rows = vec![String::new()];
    for (space, piece) in pieces(text) {
        let current = rows.last_mut().unwrap();
        let joined = format!("{current}{}{piece}", if space && !current.is_empty() { " " } else { "" });
        if !current.is_empty() && measure(&joined, text_size, face, 0.0) > width {
            rows.push(piece);
        } else {
            *current = joined;
        }
    }
    rows
}

#[derive(Clone, Copy)]
pub struct Text {
    /// Letter size, in screen units, as in the game's styles.
    pub size: f32,
    pub face: Face,
    pub color: Color,
    pub side: Align,
    pub gap: f32,
    /// Thickness of the dark outline around it, as in the texts over the world.
    pub outline: f32,
    /// Color of the outline.
    pub edge: (u8, u8, u8),
}

impl Canvas {
    /// `y` is the top of the capitals. Returns the width.
    pub fn text(&mut self, text: &str, x: f32, y: f32, t: Text) -> f32 {
        if t.outline > 0.0 {
            let edge = Text { color: (t.edge.0, t.edge.1, t.edge.2, t.color.3), ..t };
            for i in 0..16 {
                let (s, c) = (i as f32 * std::f32::consts::TAU / 16.0).sin_cos();
                self.raw_text(text, x, y, (c * t.outline, s * t.outline), edge);
            }
        }
        self.raw_text(text, x, y, (0.0, 0.0), t)
    }

    /// `drift` moves the letters after the baseline lands on an exact pixel, which is what keeps them sharp.
    fn raw_text(&mut self, text: &str, x: f32, y: f32, drift: (f32, f32), t: Text) -> f32 {
        let text_size = t.size;
        let width = measure(text, text_size, t.face, t.gap);
        let mut pen = drift.0 + match t.side {
            Align::Left => x,
            Align::Middle => x - width / 2.0,
            Align::Right => x - width,
        };
        let e = self.scale;
        let base = ((y + cap_height(t.face) * text_size) * e).round() + drift.1 * e;
        let k = text_size * e;
        for c in text.chars() {
            let d = glyph(t.face, c);
            let mut contour = Contour::default();
            let (ox, oy) = (pen * e, base);
            for (kind, v) in &d.steps {
                match kind {
                    0 => contour.moving(ox + v[0] * k, oy + v[1] * k),
                    1 => contour.row(ox + v[0] * k, oy + v[1] * k),
                    _ => contour.curve(ox + v[0] * k, oy + v[1] * k, ox + v[2] * k, oy + v[3] * k),
                }
            }
            self.paint(&mut contour, &Paint::Solid(t.color));
            pen += d.advance * text_size + t.gap;
        }
        width
    }

    /// A single sign, with the middle of its drawing at `cx`, `cy`, this tall and turned right by this many degrees.
    pub fn sign(&mut self, c: char, face: Face, [cx, cy]: [f32; 2], height_px: f32, degrees: f32, color: Color) {
        let d = glyph(face, c);
        let points = || d.steps.iter().flat_map(|(kind, v)| v[..if *kind == 2 { 4 } else { 2 }].chunks(2));
        let (mut from, mut until) = ([f32::MAX; 2], [f32::MIN; 2]);
        points().for_each(|p| (0..2).for_each(|i| (from[i], until[i]) = (from[i].min(p[i]), until[i].max(p[i]))));
        let (k, e) = (height_px / (until[1] - from[1]), self.scale);
        let (s, co) = degrees.to_radians().sin_cos();
        let at = |v: &[f32]| {
            let (x, y) = ((v[0] - (from[0] + until[0]) / 2.0) * k, (v[1] - (from[1] + until[1]) / 2.0) * k);
            ((cx + x * co - y * s) * e, (cy + x * s + y * co) * e)
        };
        let mut contour = Contour::default();
        for (kind, v) in &d.steps {
            let (x, y) = at(&v[..2]);
            match kind {
                0 => contour.moving(x, y),
                1 => contour.row(x, y),
                _ => {
                    let (fx, fy) = at(&v[2..]);
                    contour.curve(x, y, fx, fy);
                }
            }
        }
        self.paint(&mut contour, &Paint::Solid(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_exists_in_every_face() {
        for face in [Face::Normal, Face::Bold, Face::Narrow, Face::Heavy, Face::Robin, Face::RobinStrong] {
            assert!((0.6..0.8).contains(&cap_height(face)), "{face:?}: {}", cap_height(face));
            let f = &fonts()[face as usize];
            for c in "AZaz09 áàâãéêíóôõúüçÁÀÂÃÉÊÍÓÔÕÚÇ$%.,:;!?/()+-–—·•…°ºª↑↓→←×✓₿“”".chars() {
                assert!(f.contains_key(&c), "{face:?} does not have {c}");
            }
        }
        // The two number faces only write prices and measures.
        for (face, letters) in [(Face::Price, "$0123456789.,—"), (Face::Fixed, "0123456789.,%$ MH/sW°C—deBTC")] {
            let f = &fonts()[face as usize];
            assert!(letters.chars().all(|c| f.contains_key(&c)), "{face:?}");
        }
        let n = |c: char| glyph(Face::Fixed, c).advance;
        assert!(('1'..='9').all(|c| n(c) == n('0')));
    }

    #[test]
    fn capitals_have_the_requested_height() {
        let mut t = Canvas::new(80.0, 60.0, 1.0);
        t.text("H", 10.0, 10.0, Text { size: 30.0 / cap_height(Face::Bold), face: Face::Bold, color: (255, 255, 255, 1.0), side: Align::Left, gap: 0.0, outline: 0.0, edge: (0, 0, 0) });
        let scanlines: Vec<usize> = (0..60).filter(|y| (0..80).any(|x| t.px[(y * 80 + x) * 4 + 3] > 128)).collect();
        assert!(scanlines[0].abs_diff(10) <= 1 && scanlines.last().unwrap().abs_diff(39) <= 1, "{scanlines:?}");
    }

    #[test]
    fn cutting_and_wrapping_respect_the_width() {
        let s = fit("Bitcoin mining in the garage", 20.0, Face::Normal, 0.0, 120.0);
        assert!(s.ends_with('…') && measure(&s, 20.0, Face::Normal, 0.0) <= 120.0);
        assert_eq!(fit("Hi", 20.0, Face::Normal, 0.0, 120.0), "Hi");
        let l = wrap("Buy cards at an electronics shop: follow the icon on the map.", 20.0, Face::Normal, 200.0);
        assert!(l.len() > 1 && l.iter().all(|l| measure(l, 20.0, Face::Normal, 0.0) <= 200.0), "{l:?}");
    }
}
