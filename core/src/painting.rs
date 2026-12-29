//! The finished screens, in layers. The whole screen follows the game's gun store: the list (screens 000554 and
//! 000929) and the meter panel (000537), with a photo of the place next to the list. The app follows the phone's own apps (000911 and
//! 000678), in the color of the gang. Sizes and colors were checked on 4K captures of the game. Everything here is in a
//! height of 1080. The phone glass is 864 by 1536.

use crate::canvas::{Canvas, Color, Contour, Figure, Paint};
use crate::data::Art;
use crate::figures::{self, figure, Hint};
use crate::gang::{Gang, CODE_LENGTH, NAME_MAX};
use crate::keypad::{display_box, key_box};
use crate::lang::t;
use crate::letter::{cap_height, fit, measure, wrap, Align, Face, Text};
use crate::menu::*;
use crate::news::dollars;
use crate::photos;
use crate::places::PLACES;
use std::cell::RefCell;
use std::rc::Rc;

type Rgb = (u8, u8, u8);

const LIGHT: Color = (249, 249, 249, 1.0);
const WHITE: Color = (255, 255, 255, 1.0);
const TEXT: Color = (230, 230, 230, 1.0);
const FAINT: Color = (171, 171, 171, 1.0);
const DISABLED: Color = (103, 103, 103, 1.0);
const DARK: Color = (32, 32, 44, 1.0);
const BLACK: Color = (17, 17, 17, 1.0);
const RED: Color = (216, 48, 58, 1.0);
const GREEN: Color = (122, 221, 149, 1.0);
const FROM_WALLET: Rgb = (119, 215, 119);
const FROM_BUCKME: Rgb = (194, 132, 255);

/// The buttons shown in the footer: the player's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hints {
    pub accept: Hint,
    pub back: Hint,
    pub tab_left: Hint,
    pub tab_right: Hint,
    pub turn_left: Hint,
    pub turn_right: Hint,
    pub up: Hint,
    pub down: Hint,
    pub left: Hint,
    pub right: Hint,
}

/// Each piece of the screen is one image: only what changed goes to the game again. The list and the glass may come in
/// two halves, and the photo comes in four.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Background,
    Photo0,
    Photo1,
    Photo2,
    Photo3,
    Header,
    Balances,
    List,
    ListBottom,
    Panel,
    Buttons,
    Message,
    Move,
    /// One color under the whole glass: where a window is open and its picture has not arrived, it is what shows.
    Under,
    GlassTop,
    GlassBottom,
}

const PHOTO: [Part; 4] = [Part::Photo0, Part::Photo1, Part::Photo2, Part::Photo3];

pub struct Layer {
    pub part: Part,
    /// Corner and size in screen pixels; on the phone glass, in fractions of it.
    pub pos: [f32; 4],
    pub canvas: Canvas,
    /// A number made from the pixels: the same number means nothing changed.
    pub checksum: u64,
    /// The pictures of the game that go right before this layer, under it.
    pub pictures: Vec<Picture>,
}

impl Layer {
    fn new(part: Part, pos: [f32; 4], canvas: Canvas) -> Self {
        Layer { part, pos, checksum: checksum(&canvas.px, canvas.w), canvas, pictures: Vec::new() }
    }
}

/// A picture of the game's own, drawn by its name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub name: &'static str,
    /// The same measures as the layer's. With no size it does not show yet: it is only about to be needed.
    pub pos: [f32; 4],
    /// The piece of the picture that shows: left, top, right and bottom, from 0 to 1.
    pub uv: [f32; 4],
}

impl Picture {
    fn soon(art: Art) -> Self {
        Picture { name: art.name, pos: [0.0; 4], uv: [0.0, 0.0, 1.0, 1.0] }
    }
    /// Fills this rectangle, cutting what is left over; a square one stays whole, in the middle.
    fn filling(art: Art, [x, y, w, h]: [f32; 4]) -> Self {
        if art.square {
            let side = h.min(w);
            return Picture { name: art.name, pos: [x + (w - side) / 2.0, y + (h - side) / 2.0, side, side], uv: [0.0, 0.0, 1.0, 1.0] };
        }
        // The game blends the edge of every picture with black: a little of each side stays out.
        const OUT: f32 = 0.008;
        // The picture is twice as wide as tall.
        let shape = w / h / 2.0;
        let (u, v) = (0.5 * shape.min(1.0) * (1.0 - 2.0 * OUT), 0.5 * (1.0 / shape).min(1.0) * (1.0 - 2.0 * OUT));
        Picture { name: art.name, pos: [x, y, w, h], uv: [0.5 - u, 0.5 - v, 0.5 + u, 0.5 + v] }
    }
    /// Only what is between these two heights.
    fn between(self, top: f32, foot: f32) -> Self {
        let [x, y, w, h] = self.pos;
        let (a, b) = (y.max(top), (y + h).min(foot));
        if b <= a {
            return Picture { pos: [0.0; 4], ..self };
        }
        let (v0, k) = (self.uv[1], (self.uv[3] - self.uv[1]) / h);
        Picture { pos: [x, a, w, b - a], uv: [self.uv[0], v0 + (a - y) * k, self.uv[2], v0 + (b - y) * k], ..self }
    }
    /// From the units of the glass to fractions of it.
    fn on_glass(self) -> Self {
        let [x, y, w, h] = self.pos;
        Picture { pos: [x / GLASS.0, y / GLASS.1, w / GLASS.0, h / GLASS.1], ..self }
    }
    /// From units of the screen to its pixels.
    fn on_screen(self, scale: f32) -> Self {
        Picture { pos: self.pos.map(|v| (v * scale).round()), ..self }
    }
}

/// The game's screen: width and height in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub w: f32,
    pub h: f32,
}

impl Viewport {
    /// Pixels per unit. On a narrow screen the width decides: the menu needs 1280 units.
    pub fn scale(&self) -> f32 {
        (self.h / 1080.0).min(self.w / 1280.0).max(0.3)
    }
    fn units(&self) -> (f32, f32) {
        (self.w / self.scale(), self.h / self.scale())
    }
}

fn checksum(px: &[u8], w: usize) -> u64 {
    px.chunks_exact(8).fold(0xCBF2_9CE4_8422_2325 ^ w as u64, |h, b| {
        (h.rotate_left(5) ^ u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])).wrapping_mul(0x517C_C1B7_2722_0A95)
    })
}

/// A list larger than this comes in two halves. Delivering 0.9 MB to the game took at most 2.75 ms in 83 tries, one
/// image per frame.
const MAXIMUM: usize = 1 << 20;
struct Sheet {
    scale: f32,
    ready: Vec<Layer>,
}

impl Sheet {
    /// A layer of this size at this place, in units; the corner lands on an exact pixel, or the letters blur.
    fn layer(&mut self, parts: [Part; 2], x: f32, y: f32, w: f32, h: f32, paints: impl FnOnce(&mut Canvas)) {
        let mut t = Canvas::new(w, h, self.scale);
        paints(&mut t);
        let pos = [(x * self.scale).round(), (y * self.scale).round(), t.w as f32, t.h as f32];
        self.put(parts, pos, t);
    }

    /// Stores the image, in two halves when it is large.
    fn put(&mut self, parts: [Part; 2], [x, y, w, h]: [f32; 4], t: Canvas) {
        if parts[0] == parts[1] || t.px.len() <= MAXIMUM {
            self.ready.push(Layer::new(parts[0], [x, y, w, h], t));
            return;
        }
        // How much of the screen one line of the image takes.
        let (scanline, k) = (t.h / 2, h / t.h as f32);
        let [up, down] = halves(&t, scanline);
        for (part, canvas, from) in [(parts[0], up, 0), (parts[1], down, scanline)] {
            self.ready.push(Layer::new(part, [x, y + from as f32 * k, w, canvas.h as f32 * k], canvas));
        }
    }
}

/// Hides these pixels without changing their color, so that neighbors blended with them do not darken.
fn hide(px: &mut [u8]) {
    px.chunks_exact_mut(4).for_each(|c| c[3] = 0);
}

/// Extra rows of the top half, under the start of the other one.
const EXCESS: usize = 2;

/// Cuts the image at this row. The game blends the edge of every image with black, half and half: the first row of a
/// piece comes out as a dark line, even with the other half underneath. So the top half goes on under the other one,
/// and the first row of the bottom half does not show: it keeps its color, with alpha 0. A translucent pixel must not
/// add up twice: the ones in the second repeated row stay only in the bottom half.
fn halves(t: &Canvas, scanline: usize) -> [Canvas; 2] {
    let (mut up, mut down) = (t.band(0, scanline + EXCESS), t.band(scanline, t.h));
    up.px[(scanline + 1) * t.w * 4..].chunks_exact_mut(4).filter(|c| c[3] < 255).for_each(|c| c[3] = 0);
    hide(&mut down.px[..t.w * 4]);
    [up, down]
}

// The game's letters -------------------------------------------------------------------------------------------------------

fn style(size: f32, face: Face, gap: f32, color: Color) -> Text {
    Text { size, face, color, side: Align::Left, gap, outline: 0.0, edge: (BLACK.0, BLACK.1, BLACK.2) }
}
/// One-line title and product name (MENU_SUBHEADER, STORE_TEXT_TITLE).
fn title(color: Color) -> Text {
    style(36.0, Face::Narrow, 0.3, color)
}
/// Tabs, panel and meters.
fn narrow(color: Color) -> Text {
    style(26.0, Face::Narrow, 0.45, color)
}
/// List, sentences, counter and status.
fn normal(color: Color) -> Text {
    style(26.0, Face::Normal, -0.1, color)
}
/// Button hints.
fn heavy(color: Color) -> Text {
    style(26.0, Face::Heavy, 0.35, color)
}

impl Text {
    fn right(self) -> Self {
        Text { side: Align::Right, ..self }
    }
    fn middle(self) -> Self {
        Text { side: Align::Middle, ..self }
    }
    /// The game's outline of value 12, as a fraction of the letter size.
    fn outline_12(self) -> Self {
        Text { outline: self.size * 0.069, ..self }
    }
    fn width(&self, text: &str) -> f32 {
        measure(text, self.size, self.face, self.gap)
    }
    /// The text and the letter that go in this width: the letter shrinks up to a quarter, and only then the text is cut.
    fn fit(self, text: &str, width: f32) -> (String, Self) {
        let k = (width / self.width(text)).clamp(0.75, 1.0);
        let e = Text { size: self.size * k, gap: self.gap * k, ..self };
        // The spare tenth is for the rounding: a text shrunk to fit exactly must not be cut.
        (fit(text, e.size, e.face, e.gap, width + 0.1), e)
    }
}


fn strength(c: Color, a: f32) -> Color {
    (c.0, c.1, c.2, a)
}
fn rgb(c: Color) -> Rgb {
    (c.0, c.1, c.2)
}

/// Text sitting on this line. Returns the width.
fn write_text(p: &mut Canvas, text: &str, x: f32, base: f32, e: Text) -> f32 {
    p.text(text, x, base - cap_height(e.face) * e.size, e)
}
/// The same, inside this width.
fn write_within(p: &mut Canvas, text: &str, x: f32, base: f32, e: Text, width: f32) -> f32 {
    let (text, e) = e.fit(text, width);
    write_text(p, &text, x, base, e)
}

/// The value of one of the game's gradients at this place in the box: the points are (place, strength).
fn ramp(points: &[(f32, f32)], t: f32) -> f32 {
    let i = points.iter().position(|p| t < p.0);
    match i {
        Some(0) => points[0].1,
        None => points[points.len() - 1].1,
        Some(i) => {
            let ((a, x), (b, y)) = (points[i - 1], points[i]);
            x + (y - x) * (t - a) / (b - a)
        }
    }
}

/// Where this place in the box (from 0 to 1) falls on a rotated gradient. The game rotates inside the box already
/// stretched, and its zero points up: the math matches the captures within 0.05.
fn rotated(u: f32, v: f32, degrees: f32) -> f32 {
    let (s, c) = (degrees + 90.0).to_radians().sin_cos();
    0.5 + (u - 0.5) * c + (v - 0.5) * s
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t + 0.5) as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}
fn light_of(c: Rgb) -> f32 {
    c.0 as f32 * 0.3 + c.1 as f32 * 0.59 + c.2 as f32 * 0.11
}
fn solid(c: Rgb) -> Color {
    (c.0, c.1, c.2, 1.0)
}

/// The colors of a screen, all from the color of the gang.
struct Tint {
    /// Dark letters can be read over it.
    accent: Rgb,
    /// The background, from top to bottom.
    top: Rgb,
    bottom: Rgb,
    card: Rgb,
    soft: Rgb,
}

fn tint(g: &Gang) -> Tint {
    let color = g.rgb();
    let accent = mix(color, (255, 255, 255), ((130.0 - light_of(color)) / (255.0 - light_of(color))).max(0.0));
    let top = mix((10, 10, 14), color, 0.16);
    Tint { accent, top, bottom: mix((9, 9, 12), color, 0.04), card: mix((30, 30, 36), color, 0.13), soft: mix((190, 190, 196), color, 0.15) }
}

/// The same color, no brighter than this: white letters can be read over it.
fn shaded(c: Rgb, light: f32) -> Rgb {
    mix((0, 0, 0), c, (light / light_of(c)).min(1.0))
}

/// Every layer of the menu's top screen.
pub fn paint(menu: &Menu, g: &Gang, balances: Balances, hints: &Hints, viewport: Viewport) -> Vec<Layer> {
    match menu.screen() {
        None => Vec::new(),
        Some(s) if s.on_phone() => glass(&tint(g), |p, c| app(p, c, menu, g, s)),
        Some(Screen::Keypad(_)) => over_the_keypad(menu, g, hints, viewport),
        Some(_) => whole_screen(menu, g, balances, hints, viewport),
    }
}

// The whole screen ---------------------------------------------------------------------------------------------------------

const MARGIN: f32 = 32.0;
/// All of the game's text starts one pixel after the edge of its box.
const X: f32 = MARGIN + 1.0;
/// Margin around each layer, so that the outline of the letters is not cut.
const SLACK: f32 = 8.0;

/// The strength of the dark veil at this place on the screen (from 0 to 1 both ways): 000251@239-300, a column 1125
/// parts of 2160 wide.
fn veil(u: f32, v: f32) -> f32 {
    ramp(&[(0.13, 1.0), (0.37, 0.5), (0.6, 0.0)], rotated(u * 2160.0 / 1125.0, v, -65.0))
}

/// The background goes small and the game stretches it: the game blurred and almost black, as in the shop.
fn background(viewport: Viewport) -> Layer {
    let mut canvas = Canvas::new(192.0, 108.0, 1.0);
    canvas.per_pixel(0.0, 0.0, 192.0, 108.0, |u, v| {
        let a = veil(u, v);
        let brightness = 5.0 + 15.0 * (-((u - 0.73) / 0.2).powi(2) - ((v - 0.03) / 0.16).powi(2)).exp();
        let m = |c: u8| (brightness + (c as f32 - brightness) * a + 0.5) as u8;
        (m(DARK.0), m(DARK.1), m(DARK.2), 1.0)
    });
    Layer::new(Part::Background, [0.0, 0.0, viewport.w, viewport.h], canvas)
}

/// Where the photo goes, in units: to the right of the list and above the panel. On a narrow screen it loses its sides.
fn photo_frame(viewport: Viewport) -> [f32; 4] {
    let (wide, tall) = (photos::SIZE.0 as f32, photos::SIZE.1 as f32);
    let (w, _) = viewport.units();
    let wide = (w - 2.0 * MARGIN - 488.0 - 40.0).min(wide);
    [w - MARGIN - wide, LIST_Y, wide, tall]
}

/// The photo of the place, with a dot for each one there is, and where it goes on the screen: corner, width and how much a
/// pixel of it is worth.
fn framed_photo((place, angle): (u8, u8), viewport: Viewport) -> Option<(Canvas, [f32; 4])> {
    thread_local! {
        /// The last one opened: moving over the rows of a place must not open it again.
        static LAST: RefCell<Option<((u8, u8), Rc<Figure>)>> = const { RefCell::new(None) };
    }
    let fig = LAST.with(|l| {
        let mut l = l.borrow_mut();
        if l.as_ref().is_none_or(|(which, _)| *which != (place, angle)) {
            *l = photos::photo(place, angle).map(|f| ((place, angle), Rc::new(f)));
        }
        l.as_ref().map(|(_, f)| f.clone())
    });
    let fig = fig?;
    // On whole pixels of the screen: at 1080 rows each pixel of the photo is one of them.
    let [px, py, pw, ph] = photo_frame(viewport).map(|v| (v * viewport.scale()).round());
    let k = ph / fig.h as f32;
    let (w, h) = (((pw / k).round() as usize).clamp(1, fig.w), fig.h);
    let x0 = (fig.w - w) / 2;
    let mut whole = Canvas::new(w as f32, h as f32, 1.0);
    for (line, from) in whole.px.chunks_exact_mut(w * 4).zip(fig.px.chunks_exact(fig.w * 4)) {
        line.copy_from_slice(&from[x0 * 4..(x0 + w) * 4]);
    }
    for i in 0..photos::EACH {
        let (x, y) = (w as f32 / 2.0 + (i as f32 - (photos::EACH - 1) as f32 / 2.0) * 24.0, h as f32 - 24.0);
        whole.circle(x, y, 7.0, strength(DARK, 0.7));
        whole.circle(x, y, 5.0, if i == angle as usize % photos::EACH { WHITE } else { (150, 150, 156, 1.0) });
    }
    Some((whole, [px, py, pw, k]))
}

/// The same, in four bands: whole, it would not fit in one image of the plugin.
fn photo_layers(which: (u8, u8), viewport: Viewport) -> Vec<Layer> {
    let Some((whole, [px, py, pw, k])) = framed_photo(which, viewport) else { return Vec::new() };
    let (w, h) = (whole.w, whole.h);
    let each = h / 4;
    (0..4).map(|i| {
        let from = i * each;
        let mut canvas = whole.band(from, if i < 3 { from + each + EXCESS } else { h });
        if i > 0 {
            hide(&mut canvas.px[..w * 4]);
        }
        Layer::new(PHOTO[i], [px, py + from as f32 * k, pw, canvas.h as f32 * k], canvas)
    }).collect()
}

const LIST_STEP: f32 = 62.5;
const LIST_Y: f32 = 158.0;
/// Where the name and the value of a list row fit.
const LINE_WIDTH: f32 = 454.0;
/// Rows of the list on the screen at a time.
const IN_SIGHT: usize = 12;

/// The first row on the screen: the chosen one stays near the middle.
fn first_in_sight(count: usize, cursor: usize) -> usize {
    cursor.saturating_sub(IN_SIGHT / 2).min(count.saturating_sub(IN_SIGHT))
}

/// The verb of the accept button.
fn verb(act: Act) -> &'static str {
    match act {
        Act::Go(_) | Act::Full(_) => t("OPEN"),
        Act::BuyPlace(_) => t("BUY"),
        Act::Attack(_) => t("ATTACK"),
        Act::Way(_) => t("MARK"),
        Act::TakeGun(_) => t("TAKE"),
        Act::Put(_) => t("MOVE"),
        _ => t("SELECT"),
    }
}

fn whole_screen(menu: &Menu, g: &Gang, balances: Balances, hints: &Hints, viewport: Viewport) -> Vec<Layer> {
    let view = menu.view(g);
    let c = tint(g);
    let cursor = menu.cursor().min(view.rows.len().saturating_sub(1));
    let mut f = Sheet { scale: viewport.scale(), ready: vec![background(viewport)] };
    f.ready.extend(view.photo.map(|p| photo_layers(p, viewport)).unwrap_or_default());
    let (w, h) = viewport.units();
    f.layer([Part::Header; 2], MARGIN - SLACK, 20.0, 748.0 + 2.0 * SLACK, 100.0, |p| header(p, menu, &view, hints));
    f.layer([Part::Balances; 2], w - MARGIN - 300.0, 20.0, 300.0 + SLACK, 124.0, |p| balances_block(p, balances, g.cash, c.accent));
    let sight = view.rows.len().min(IN_SIGHT);
    let height = (sight - 1) as f32 * LIST_STEP + 66.0;
    f.layer([Part::List, Part::ListBottom], MARGIN, LIST_Y, 488.0 + 16.0, height, |p| list(p, &view.rows, cursor));

    // From here down everything is counted from the foot of the screen.
    let y = |from_top: f32| h - 1080.0 + from_top;
    let row = &view.rows[cursor];
    let mut top_of_panel = 992.0;
    let mut pictures = Vec::new();
    if !view.blocks.is_empty() {
        let (name, first) = match view.photo {
            Some((i, _)) => (PLACES[i as usize].title(), &view.blocks[0]),
            None => (view.title.clone(), &view.blocks[0]),
        };
        let kind = match first {
            Block::Measure { name, value, .. } => format!("{name}: {value}"),
            _ => String::new(),
        };
        let (rows, top) = (&view.blocks[1..], 992.0 - panel_height(&view.blocks[1..]));
        // The layer starts on a whole pixel; the remainder goes inside it.
        let (x, from) = (w - MARGIN - 418.0, y(top.floor()));
        f.layer([Part::Panel; 2], x, from, 418.0, 992.0 - top.floor(), |p| panel(p, &name, &kind, rows, c.accent, top.fract()));
        top_of_panel = top.floor();
        // Who has the pictures shows the one of the chosen row on top of the panel.
        if view.rows.iter().any(|r| r.art.is_some()) {
            if let Some(art) = row.art {
                pictures.push(Picture::filling(art, [x, from - 209.0, 418.0, 209.0]).on_screen(f.scale));
            }
            for n in [cursor + 1, cursor.wrapping_sub(1), cursor + 2] {
                pictures.extend(view.rows.get(n).and_then(|r| r.art).map(Picture::soon));
            }
            top_of_panel -= 209.0;
        }
    }

    f.layer([Part::Buttons; 2], MARGIN - SLACK, y(996.0), w - 2.0 * MARGIN + 2.0 * SLACK, 68.0, |p| {
        divider(p, SLACK, 0.0);
        let mut buttons = vec![(t("BACK"), vec![hints.back], true)];
        if row.act != Act::Nothing {
            buttons.push((verb(row.act), vec![hints.accept], row.can()));
        }
        if view.photo.is_some() {
            buttons.push((t("PHOTO"), vec![hints.turn_left, hints.turn_right], true));
        }
        if row.adjusts {
            buttons.push((t("CHANGE"), vec![hints.left, hints.right], row.can()));
        }
        let start = footer_hints(p, &buttons, w - 2.0 * MARGIN + SLACK - 6.5, 35.0);
        let bad = menu.message.as_ref().filter(|m| !m.good).map(|m| m.text.as_str()).or(row.why.as_deref());
        foot(p, bad, &row.note, start - 24.0);
    });
    if let Some(buttons) = f.ready.last_mut() {
        buttons.pictures = pictures;
    }
    if let Some(m) = menu.message.as_ref().filter(|m| m.good) {
        // One line above the shop's, where the game itself writes what was paid.
        message(&mut f, m, w, y(386.8f32.min(top_of_panel - 30.0)));
    }
    f.ready
}

/// What goes over the keypad of a door, that the camera shows from right in front: the highlighted key, the digits on its
/// display, what to do and the buttons.
fn over_the_keypad(menu: &Menu, g: &Gang, hints: &Hints, viewport: Viewport) -> Vec<Layer> {
    /// The digits of a display like this one, almost black over its gray.
    const INK: Color = (24, 26, 28, 0.92);
    const AROUND: f32 = 4.0;
    let mut f = Sheet { scale: viewport.scale(), ready: Vec::new() };
    let (w, h) = viewport.units();
    let place = |[x, y, bw, bh]: [f32; 4]| [w / 2.0 + x * h, h / 2.0 + y * h, bw * h, bh * h];

    let [x, y, bw, bh] = place(display_box());
    f.layer([Part::Panel; 2], x, y, bw, bh, |p| {
        let (e, step) = (style(bh * 0.74, Face::Heavy, 0.0, INK), bw / (CODE_LENGTH as f32 + 1.0));
        let base = (bh + cap_height(e.face) * e.size) / 2.0;
        for i in 0..CODE_LENGTH {
            let at = step * (i as f32 + 1.0);
            match menu.keypad.digits.get(i..=i) {
                Some(d) => _ = write_text(p, d, at, base, e.middle()),
                None => p.rounded(at - step * 0.28, base - bh * 0.08, step * 0.56, bh * 0.08, bh * 0.03, strength(INK, 0.45)),
            }
        }
    });
    let [x, y, bw, bh] = place(key_box(menu.keypad.key));
    f.layer([Part::List; 2], x - AROUND, y - AROUND, bw + 2.0 * AROUND, bh + 2.0 * AROUND, |p| {
        p.rounded(AROUND, AROUND, bw, bh, 7.0, strength(WHITE, 0.16));
        p.frame_box(AROUND - 2.0, AROUND - 2.0, bw + 4.0, bh + 4.0, 8.0, 3.5, WHITE);
    });

    // The map of the game stays on the screen, at the bottom left: what went wrong goes under the title.
    f.layer([Part::Header; 2], MARGIN - SLACK, 20.0, 748.0, 104.0, |p| {
        write_within(p, &menu.view(g).title.to_uppercase(), SLACK + 1.0, 39.0, title(LIGHT).outline_12(), 730.0);
        if let Some(m) = menu.message.as_ref().filter(|m| !m.good) {
            p.figure(figure("locked"), SLACK, 59.0, 32.0, 32.0, Some(rgb(FAINT)), 1.0);
            write_within(p, &m.text, SLACK + 41.0, 84.0, normal(TEXT).outline_12(), 690.0);
        }
    });
    f.layer([Part::Buttons; 2], MARGIN - SLACK, h - 1080.0 + 996.0, w - 2.0 * MARGIN + 2.0 * SLACK, 68.0, |p| {
        let back = if menu.keypad.digits.is_empty() { t("BACK") } else { t("ERASE") };
        let buttons = [(back, vec![hints.back], true), (t("SELECT"), vec![hints.accept], true), (t("MOVE"), vec![hints.up, hints.down, hints.left, hints.right], true)];
        footer_hints(p, &buttons, w - 2.0 * MARGIN + SLACK - 6.5, 35.0);
    });
    f.ready
}

/// The path, the name of the screen and the tabs.
fn header(p: &mut Canvas, menu: &Menu, view: &View, hints: &Hints) {
    let (x0, y0) = (X - MARGIN + SLACK, -20.0);
    let mut x = x0;
    if !view.path.is_empty() {
        let half = strength(TEXT, 0.5);
        x += write_within(p, &view.path, x, y0 + 59.0, title(half), 360.0) + 13.1;
        p.polygon(&[(x + 5.0, y0 + 28.0), (x + 10.0, y0 + 28.0), (x + 5.0, y0 + 64.0), (x, y0 + 64.0)], half);
        x += 21.0;
    }
    write_within(p, &view.title.to_uppercase(), x, y0 + 59.0, title(LIGHT), x0 + 747.0 - x);
    if view.tabs.is_empty() {
        return;
    }
    let y = y0 + 76.0;
    figures::button(p, hints.tab_left, SLACK, y + 2.0, 32.0, true);
    // Each text starts 37.1 after the end of the one before; the tab goes 17 past it on each side.
    let mut x = SLACK + 48.0 + 17.0;
    for (i, n) in view.tabs.iter().map(|n| t(n)).enumerate() {
        let e = narrow(if i == menu.tab() { BLACK } else { LIGHT });
        let w = e.width(n);
        tab(p, x, y, w, i > 0, i + 1 < view.tabs.len(), i == menu.tab());
        write_text(p, n, x, y + 27.4, e);
        x += w + 37.1;
    }
    figures::button(p, hints.tab_right, x - 37.1 + 19.8 + 16.3, y + 2.0, 32.0, true);
}

/// The trapezoid of the tab, measured pixel by pixel on a 4K frame: 83 degrees on each side that touches another tab,
/// straight at the ends. `x` and `w` are the text's. The border is thinner at the bottom and on the right; on the
/// selected one only the top and the left ones are visible.
fn tab(p: &mut Canvas, x: f32, y: f32, w: f32, left: bool, right: bool, chosen: bool) {
    let (up, down, thick, thin) = if chosen { (y + 0.75, y + 35.25, 1.25, 0.0) } else { (y + 0.5, y + 35.9, 1.5, 0.9) };
    let drops = (90f32 - 83.0).to_radians().tan();
    let e = |v: f32| x - if left { 12.65 + (v - y - 0.5) * drops } else { 16.25 };
    let d = |v: f32| x + w + if right { 19.3 - (v - y - 0.5) * drops } else { 19.8 };
    let frame = |from: f32, until: f32, a: f32, b: f32| [(e(from) + a, from), (d(from) - b, from), (d(until) - b, until), (e(until) + a, until)];
    let outside = frame(up, down, 0.0, 0.0);
    p.polygon(&outside, if chosen { LIGHT } else { strength(LIGHT, 0.1) });
    // The inner one, drawn in reverse, opens the hole.
    let mut inside = frame(up + thick, down - thin, thick, thin);
    inside.reverse();
    let mut edge = Contour::default();
    for q in [outside, inside] {
        edge.polygon(&q.map(|(x, y)| (x * p.scale, y * p.scale)));
    }
    p.paint(&mut edge, &Paint::Solid(if chosen { strength(DARK, 0.3) } else { strength(LIGHT, 0.2) }));
}

/// The money the way the game shows it: the gang's cash above, then the player's BuckMe and wallet.
fn balances_block(p: &mut Canvas, s: Balances, cash: i64, accent: Rgb) {
    let all = [(Some(cash), "", accent), (s.buckme, "buckme", FROM_BUCKME), (s.wallet, "wallet", FROM_WALLET)];
    for (n, (v, icon, color)) in all.into_iter().filter(|d| d.0.is_some()).enumerate() {
        let y = n as f32 * 38.0 - 20.0;
        write_text(p, &dollars(v.unwrap_or(0)), 300.0 - 43.4, y + 54.3, style(32.0, Face::Price, 0.0, LIGHT).right().outline_12());
        let (cx, cy) = (300.0 - 17.0, y + 45.0);
        p.circle(cx, cy, 16.5, strength(DARK, 0.6));
        p.frame_box(cx - 17.0, cy - 17.0, 34.0, 34.0, 17.0, 1.5, DARK);
        p.circle(cx, cy, 13.0, (49, 49, 49, 1.0));
        p.frame_box(cx - 13.0, cy - 13.0, 26.0, 26.0, 13.0, 1.5, DARK);
        if icon.is_empty() {
            figures::crown(p, cx, cy, 11.0, solid(color));
        } else {
            p.figure(figure(icon), cx - 12.0, cy - 12.0, 24.0, 24.0, Some(color), 1.0);
        }
    }
}

/// The gradient of the highlighted row, at -85 degrees, ends at its corners: the math matches three captures within
/// 0.01.
fn row_gradient(u: f32, v: f32) -> f32 {
    let (s, c) = 5f32.to_radians().sin_cos();
    0.5 + (rotated(u, v, -85.0) - 0.5) / (s + c)
}

/// The rows in sight, and where they are in the whole list. The layer starts at the first of them.
fn list(p: &mut Canvas, rows: &[Row], cursor: usize) {
    let first = first_in_sight(rows.len(), cursor);
    let sight = first..rows.len().min(first + IN_SIGHT);
    // The highlighted row comes last: it covers the divider of the one above.
    for n in sight.clone().filter(|n| *n != cursor).chain([cursor]) {
        let (l, y) = (&rows[n], (n - first) as f32 * LIST_STEP);
        let color = match (n == cursor, l.can()) {
            (false, true) => TEXT,
            (false, false) => FAINT,
            (true, true) => DARK,
            (true, false) => DISABLED,
        };
        if n == cursor {
            let full = if l.can() { LIGHT } else { TEXT };
            p.per_pixel(0.0, y, 488.0, 64.0, |u, v| strength(full, ramp(&[(0.5, 1.0), (1.0, 0.3)], row_gradient(u, v))));
            p.frame_box(0.0, y, 488.0, 64.0, 0.0, 1.5, strength(LIGHT, 0.3));
        } else {
            p.per_pixel(0.0, y + 62.5, 488.0, 1.5, |u, _| strength(LIGHT, ramp(&[(0.54, 0.2), (1.0, 0.0)], u)));
        }
        if let Some(c) = l.color {
            p.rect(0.0, y + 1.5, 5.0, 61.0, solid(c));
        }
        let e = normal(color);
        // On the highlighted row the value falls on the dark end of the gradient.
        let v = if n == cursor { normal(DARK) } else { e };
        let vw = if l.value.is_empty() { 0.0 } else { write_within(p, &l.value, 471.0, y + 41.0, v.right(), (LINE_WIDTH - 16.0 - e.width(&l.text)).max(LINE_WIDTH / 2.0)) + 16.0 };
        write_within(p, &l.text, 17.0, y + 41.0, e, LINE_WIDTH - vw);
    }
    if rows.len() > sight.len() {
        let height = (sight.len() - 1) as f32 * LIST_STEP + 64.0;
        let part = height / rows.len() as f32;
        p.rounded(496.0, 0.0, 6.0, height, 3.0, strength(LIGHT, 0.15));
        p.rounded(496.0, first as f32 * part, 6.0, part * sight.len() as f32, 3.0, strength(LIGHT, 0.6));
    }
}

fn divider(p: &mut Canvas, x: f32, y: f32) {
    p.per_pixel(x, y, 748.0, 1.5, |u, _| strength(LIGHT, ramp(&[(0.54, 0.2), (1.0, 0.0)], u)));
}

/// The foot, on the left: what went wrong or why the row is locked; if nothing, the sentence of the row.
fn foot(p: &mut Canvas, bad: Option<&str>, note: &str, end: f32) {
    let e = normal(TEXT).outline_12();
    match bad {
        Some(text) => {
            let (icon, color) = if text == t(NO_MONEY) { ("no_money", rgb(RED)) } else { ("locked", rgb(FAINT)) };
            p.figure(figure(icon), SLACK, 19.0, 32.0, 32.0, Some(color), 1.0);
            write_within(p, text, SLACK + 41.0, 44.0, e, end - SLACK - 41.0);
        }
        None => {
            write_within(p, note, SLACK + 1.0, 44.0, e, end - SLACK - 1.0);
        }
    }
}

const METER_STEP: f32 = 61.32;
/// A measure without a bar.
const PLAIN_STEP: f32 = 40.0;

fn panel_height(rows: &[Block]) -> f32 {
    let rows: f32 = rows.iter().map(|b| match b {
        Block::Measure { bar: Some(_), .. } => METER_STEP,
        Block::Measure { .. } => PLAIN_STEP,
        _ => 0.0,
    }).sum();
    72.6 + rows + 14.0
}

fn toned(tone: Tone, plain: Color, accent: Rgb) -> Color {
    match tone {
        Tone::Plain => plain,
        Tone::Ours => solid(accent),
        Tone::Good => GREEN,
        // The red of the game is too dark for letters.
        Tone::Bad => (255, 96, 96, 1.0),
    }
}

/// The panel on the right: what the measures are about, and each one of them.
fn panel(p: &mut Canvas, name: &str, kind: &str, rows: &[Block], accent: Rgb, y0: f32) {
    let (w, height) = (418.0, panel_height(rows));
    p.tone(0.0, y0, w, 72.6, 0.0, &Paint::Across(strength(DARK, 0.7), DARK));
    // Over a photo the light veil of the game is not enough for the letters: a dark one goes first.
    p.rect(0.0, y0 + 72.6, w, height - 72.6, strength(DARK, 0.72));
    p.rect(0.0, y0 + 72.6, w, height - 72.6, strength(LIGHT, 0.07));
    p.frame_box(0.0, y0, w, height, 0.0, 1.5, strength(DARK, 0.3));
    write_within(p, &name.to_uppercase(), 13.0, y0 + 31.1, narrow(LIGHT), 390.0);
    write_within(p, kind, 13.0, y0 + 59.5, narrow(FAINT), 390.0);
    let edge = rgb(DARK);
    let mut y = y0 + 72.6;
    for b in rows {
        let Block::Measure { name, value, tone, bar } = b else { continue };
        let base = y + if bar.is_some() { 38.85 } else { 34.0 };
        // The box of the number: only the left side is slanted, and it touches the bar.
        let (top, foot) = (base - 25.5, base + 6.0);
        // The fixed-width letter only has the numbers; with a unit, everything goes in the letter of the name.
        let face = if value.chars().all(|c| "0123456789.,$/".contains(c)) { Face::Fixed } else { Face::Narrow };
        let e = Text { edge, ..style(26.0, face, 0.45, toned(*tone, TEXT, accent)).outline_12() };
        let name_letter = Text { edge, ..narrow(TEXT).outline_12() };
        let (value, e) = e.fit(value, (392.0 - 22.0 - name_letter.width(name)).max(180.0));
        let x = 406.0 - 4.0 - e.width(&value) - 6.0;
        p.polygon(&[(x + 3.9, top), (406.0, top), (406.0, foot), (x, foot)], DARK);
        write_text(p, &value, 402.0, base, e.right());
        write_within(p, name, 13.0, base, name_letter, x - 13.0 - 6.0);
        let Some(part) = bar else {
            y += PLAIN_STEP;
            continue;
        };
        // The bar of 12 has a thin dark line around the visible part.
        let (bx, by, bw) = (13.0, foot + 0.75, 392.0);
        p.frame_box(bx - 0.75, foot, bw + 1.5, 12.0, 0.0, 0.75, DARK);
        p.rect(bx, by, bw, 10.5, strength(LIGHT, 0.3));
        p.rect(bx, by, bw * part, 10.5, toned(*tone, LIGHT, accent));
        let cx = (bx + bw * part).clamp(bx + 1.75, bx + bw - 1.75);
        p.rect(cx - 3.0, foot + 6.4 - 10.5, 6.0, 21.0, BLACK);
        p.rect(cx - 1.75, foot + 6.4 - 9.25, 3.5, 18.5, LIGHT);
        y += METER_STEP;
    }
}

/// The button hints, from right to left, with the text before the icon. `end` is where the last icon ends. Returns
/// where they start.
fn footer_hints(p: &mut Canvas, buttons: &[(&str, Vec<Hint>, bool)], end: f32, middle: f32) -> f32 {
    let mut x = end;
    for (name, keys, can) in buttons {
        for d in keys.iter().rev() {
            x -= 30.0;
            figures::button(p, *d, x, middle - 15.0, 30.0, *can);
        }
        let e = heavy(if *can { LIGHT } else { DISABLED }).outline_12();
        x -= write_text(p, name, x - 10.5, middle + 9.3, e.right()) + 10.5 + 18.0;
    }
    x + 18.0
}

/// The message for what went well: only the text and the check mark, on the right, without a box, like the shop's
/// "Purchased".
fn message(f: &mut Sheet, r: &Message, w: f32, middle: f32) {
    let e = normal(LIGHT).outline_12();
    let wide = e.width(&r.text) + 58.0;
    f.layer([Part::Message; 2], w - 32.0 - wide, middle - 21.0, wide, 42.0, |p| {
        write_text(p, &r.text, wide - 43.0, 21.0 + 8.6, e.right());
        // The figure has a margin around it: at 32.2 the disc gets the game's 30 and ends at x 1886.
        p.figure(figure("done"), wide - 33.1, 4.9, 32.2, 32.2, None, 1.0);
    });
}

/// The arrow pointing the other way.
fn flipped(f: &Figure) -> Figure {
    let px = f.px.chunks(f.w * 4).flat_map(|l| l.chunks(4).rev().flatten().copied().collect::<Vec<u8>>());
    Figure { w: f.w, h: f.h, px: px.collect() }
}

// The phone app ------------------------------------------------------------------------------------------------------------

const GLASS: (f32, f32) = (864.0, 1536.0);
/// Pixels in the image of the glass, with the same proportions. In the hand, the glass takes about 410 by 760 pixels
/// of the screen.
pub const GLASS_PIXELS: (usize, usize) = (576, 1024);
/// The sizes of the letters: the sentences, the names and the big number.
const SMALL: f32 = 36.0;
const LABEL: f32 = 42.0;
const NUMBER: f32 = 104.0;
/// The column of everything on the glass.
const LEFT: f32 = 48.0;
const WIDE: f32 = 768.0;

fn robin(size: f32, color: Color) -> Text {
    style(size, Face::Robin, 0.0, color)
}
fn strong(size: f32, color: Color) -> Text {
    style(size, Face::RobinStrong, if size == NUMBER { 0.7 } else { 0.0 }, color)
}
/// Text centered at this height.
fn centered(p: &mut Canvas, text: &str, x: f32, middle: f32, e: Text) -> f32 {
    write_text(p, text, x, middle + 0.34 * e.size, e)
}

/// Paints the whole glass and delivers it in two halves, the top one a little under the other. The game never cleans
/// what is underneath, so a plain color goes first. Over it the image is opaque, except for the first row of the bottom
/// half, which shows the top one (see `halves`), and for the windows where the pictures of the game show.
fn glass(c: &Tint, paints: impl FnOnce(&mut Canvas, &Tint) -> Vec<Picture>) -> Vec<Layer> {
    /// Repeated rows: on the tilted phone the seam does not fall on whole pixels of the screen.
    const EXCESS: usize = 4;
    let ((w, h), (points_w, points_h)) = (GLASS, GLASS_PIXELS);
    let mut p = Canvas::new(w, h, points_w as f32 / w);
    p.tone(0.0, 0.0, w, h, 0.0, &Paint::Downward(solid(c.top), solid(c.bottom)));
    let pictures = paints(&mut p, c);
    let middle = points_h / 2;
    let mut under = Canvas::new(16.0, 16.0, 1.0);
    under.rect(0.0, 0.0, 16.0, 16.0, solid(c.card));
    let mut layers = vec![Layer::new(Part::Under, [0.0, 0.0, 1.0, 1.0], under)];
    layers.extend([(Part::GlassTop, 0, middle + EXCESS), (Part::GlassBottom, middle, points_h)].map(|(part, from, until)| {
        let (mut canvas, at) = (p.band(from, until), |scanline: usize| scanline as f32 / points_h as f32);
        if part == Part::GlassBottom {
            hide(&mut canvas.px[..points_w * 4]);
        }
        Layer::new(part, [0.0, at(from), 1.0, at(until - from)], canvas)
    }));
    layers[1].pictures = pictures.into_iter().map(Picture::on_glass).collect();
    layers
}

/// What shows on the glass while the app opens: its symbol.
pub fn paint_splash(g: &Gang) -> Vec<Layer> {
    glass(&tint(g), |p, c| {
        figures::crown(p, GLASS.0 / 2.0, GLASS.1 / 2.0 - 40.0, 190.0, solid(c.accent));
        let name = if g.name.is_empty() { "ViceCrew" } else { &g.name };
        let (name, e) = strong(64.0, TEXT).middle().fit(name, 700.0);
        centered(p, &name, GLASS.0 / 2.0, GLASS.1 / 2.0 + 180.0, e);
        Vec::new()
    })
}

/// The pictures come back in units of the glass.
fn app(p: &mut Canvas, c: &Tint, menu: &Menu, g: &Gang, screen: Screen) -> Vec<Picture> {
    let view = menu.view(g);
    let mut pictures = Vec::new();
    let mut y = 152.0;
    if screen == Screen::Home {
        y = 56.0;
    } else {
        app_header(p, c, &view.title);
    }
    if screen == Screen::Name {
        keyboard(p, c, menu, g, &view.rows);
    } else {
        let y = blocks(p, c, &view, y, &mut pictures);
        rows_of(p, c, &view.rows, menu.cursor().min(view.rows.len().saturating_sub(1)), y, &mut pictures);
    }
    if let Some(m) = &menu.message {
        notice(p, c, m);
    }
    pictures
}

fn app_header(p: &mut Canvas, c: &Tint, title: &str) {
    p.figure(figure("back"), 32.0, 40.0, 48.0, 48.0, Some(c.accent), 1.0);
    let (title, e) = strong(46.0, TEXT).middle().fit(title, 600.0);
    centered(p, &title, GLASS.0 / 2.0, 66.0, e);
    figures::crown(p, 790.0, 64.0, 34.0, solid(c.accent));
}

/// The image of the glass has two pixels for every 3: an edge lands on a whole pixel, or it blurs.
fn snapped(v: f32) -> f32 {
    (v / 3.0).round() * 3.0
}
fn card(p: &mut Canvas, c: &Tint, y: f32, h: f32) {
    let (y, end) = (snapped(y), snapped(y + h));
    p.rounded(LEFT, y, WIDE, end - y, 24.0, strength(solid(c.card), 0.92));
}

const NOTE_STEP: f32 = 48.0;
const HERO: f32 = 300.0;
/// The picture at the top of a page.
const PICTURE: f32 = 342.0;

fn note_lines(text: &str) -> Vec<String> {
    wrap(text, SMALL, Face::Robin, WIDE - 24.0)
}
fn alert_lines(text: &str) -> Vec<String> {
    wrap(text, 38.0, Face::RobinStrong, WIDE - 88.0)
}
fn said_lines(text: &str) -> Vec<String> {
    wrap(text, 38.0, Face::Robin, 560.0)
}

fn block_height(b: &Block) -> f32 {
    match b {
        Block::Hero { .. } => HERO,
        Block::Picture(_) => PICTURE,
        Block::Measure { bar, .. } => if bar.is_some() { 94.0 } else { 70.0 },
        Block::Note(text) => note_lines(text).len() as f32 * NOTE_STEP + 12.0,
        Block::Alert(text) => alert_lines(text).len() as f32 * 50.0 + 44.0,
        Block::Said { line, ours } => said_lines(&line.text).len() as f32 * 48.0 + if *ours { 36.0 } else { 76.0 },
    }
}

/// The blocks of the page, from `y` down. Returns where the rows start.
fn blocks(p: &mut Canvas, c: &Tint, view: &View, mut y: f32, pictures: &mut Vec<Picture>) -> f32 {
    const BETWEEN: f32 = 20.0;
    /// The conversation leaves at least this for the orders below it.
    const FOR_ROWS: f32 = 560.0;
    let mut list = &view.blocks[..];
    let total = |l: &[Block]| l.iter().map(|b| block_height(b) + BETWEEN).sum::<f32>();
    while list.len() > 1 && matches!(list[0], Block::Said { .. }) && y + total(list) > GLASS.1 - FOR_ROWS {
        list = &list[1..];
    }
    let mut i = 0;
    while i < list.len() {
        // The measures in a row share one card.
        let run = list[i..].iter().take_while(|b| matches!(b, Block::Measure { .. })).count();
        if run > 0 {
            let height = list[i..i + run].iter().map(block_height).sum::<f32>() + 24.0;
            card(p, c, y, height);
            let mut line = y + 12.0;
            for (n, b) in list[i..i + run].iter().enumerate() {
                measure_row(p, c, b, line, n > 0);
                line += block_height(b);
            }
            (i, y) = (i + run, y + height + BETWEEN);
            continue;
        }
        let height = block_height(&list[i]);
        match &list[i] {
            Block::Hero { name, cash, under } => hero(p, c, y, name, cash, under),
            Block::Picture(art) => {
                let y = snapped(y);
                p.open(LEFT, y, WIDE, PICTURE, 24.0, |_, _| 1.0);
                pictures.push(Picture::filling(*art, [LEFT, y, WIDE, PICTURE]));
            }
            Block::Note(text) => for (n, l) in note_lines(text).iter().enumerate() {
                write_text(p, l, LEFT + 12.0, y + 34.0 + n as f32 * NOTE_STEP, robin(SMALL, solid(c.soft)));
            },
            Block::Alert(text) => {
                p.rounded(LEFT, y, WIDE, height, 24.0, (96, 22, 32, 1.0));
                p.clipped(LEFT, y, 14.0, height);
                p.rounded(LEFT, y, 60.0, height, 24.0, (255, 96, 96, 1.0));
                p.unclipped();
                for (n, l) in alert_lines(text).iter().enumerate() {
                    write_text(p, l, LEFT + 44.0, y + 58.0 + n as f32 * 50.0, strong(38.0, WHITE));
                }
            }
            Block::Said { line, ours } => bubble(p, c, y, height, &line.who, &line.text, *ours),
            Block::Measure { .. } => {}
        }
        (i, y) = (i + 1, y + height + BETWEEN);
    }
    y
}

/// The top of the first page: a card in the color of the gang, with the crown behind the numbers.
fn hero(p: &mut Canvas, c: &Tint, y: f32, name: &str, cash: &str, under: &str) {
    p.tone(LEFT, y, WIDE, HERO, 36.0, &Paint::Across(solid(shaded(c.accent, 104.0)), solid(shaded(c.accent, 46.0))));
    p.clipped(LEFT, y, WIDE, HERO);
    figures::crown(p, 690.0, y + 170.0, 190.0, (255, 255, 255, 0.10));
    p.unclipped();
    let (name, e) = strong(48.0, WHITE).fit(name, WIDE - 80.0);
    write_text(p, &name, LEFT + 40.0, y + 74.0, e);
    let (cash, e) = strong(NUMBER, WHITE).fit(cash, WIDE - 80.0);
    write_text(p, &cash, LEFT + 40.0, y + 186.0, e);
    write_within(p, under, LEFT + 40.0, y + 252.0, robin(SMALL, strength(WHITE, 0.85)), WIDE - 80.0);
}

fn measure_row(p: &mut Canvas, c: &Tint, b: &Block, y: f32, line: bool) {
    let Block::Measure { name, value, tone, bar } = b else { return };
    if line {
        p.rect(LEFT + 28.0, snapped(y), WIDE - 56.0, 1.5, strength(WHITE, 0.08));
    }
    let (left, right) = (LEFT + 28.0, LEFT + WIDE - 28.0);
    let e = robin(38.0, solid(c.soft));
    let (value, v) = strong(40.0, toned(*tone, TEXT, c.accent)).right().fit(value, (right - left - 20.0 - e.width(name)).max(330.0));
    write_text(p, &value, right, y + 48.0, v);
    write_within(p, name, left, y + 48.0, e, right - left - 20.0 - v.width(&value));
    if let Some(part) = bar {
        let (y, w) = (snapped(y + 69.0), right - left);
        p.rounded(left, y, w, 9.0, 4.5, strength(WHITE, 0.14));
        if *part > 0.0 {
            p.rounded(left, y, (w * part).max(9.0), 9.0, 4.5, toned(*tone, solid(c.accent), c.accent));
        }
    }
}

/// What someone wrote in the group: the player's on the right, in the color of the gang.
fn bubble(p: &mut Canvas, c: &Tint, y: f32, height: f32, who: &str, text: &str, ours: bool) {
    let lines = said_lines(text);
    let widest = lines.iter().map(|l| robin(38.0, TEXT).width(l)).fold(strong(30.0, TEXT).width(who), f32::max);
    let w = snapped(widest + 56.0);
    let x = if ours { LEFT + WIDE - w } else { LEFT };
    let (fill, color) = if ours { (solid(c.accent), BLACK) } else { (solid(c.card), TEXT) };
    p.rounded(x, y, w, height, 28.0, fill);
    // The corner on the side of who wrote it.
    let corner = if ours { x + w - 28.0 } else { x };
    p.rounded(corner, y + height - 28.0, 28.0, 28.0, 6.0, fill);
    let mut base = y + 48.0;
    if !ours {
        write_text(p, who, x + 28.0, y + 42.0, strong(30.0, solid(c.accent)));
        base += 40.0;
    }
    for (n, l) in lines.iter().enumerate() {
        write_text(p, l, x + 28.0, base + n as f32 * 48.0, robin(38.0, color));
    }
}

const ROW: f32 = 87.0;
const ROW_GAP: f32 = 9.0;
/// The height of each line of the sentence of the chosen row.
const UNDER: f32 = 42.0;
const ROWS_END: f32 = 1500.0;
/// A row with a picture: closed, it shows on the right; chosen, it opens to show it large above the name.
const PICTURE_ROW: f32 = 138.0;
const LARGE: f32 = 321.0;
const LARGE_MARGIN: f32 = 9.0;
/// How many rows out of sight already have their picture asked for.
const AHEAD: usize = 3;

/// The sentence below the chosen row: why it is locked or what it does.
fn under(r: &Row) -> Vec<String> {
    let text = r.why.as_deref().unwrap_or(&r.note);
    if text.is_empty() { Vec::new() } else { wrap(text, 34.0, Face::Robin, WIDE - 64.0) }
}

/// The rows of the page, from `y` to the foot of the glass. The chosen one opens to show its sentence, and the list
/// moves to keep it in sight.
fn rows_of(p: &mut Canvas, c: &Tint, rows: &[Row], cursor: usize, y: f32, pictures: &mut Vec<Picture>) {
    let sentence = rows.get(cursor).map(under).unwrap_or_default();
    let height = |n: usize| match (rows[n].art.is_some(), n == cursor) {
        (true, false) => PICTURE_ROW,
        (false, false) => ROW,
        (art, true) => ROW + if art { LARGE_MARGIN + LARGE } else { 0.0 } + if sentence.is_empty() { 0.0 } else { sentence.len() as f32 * UNDER + 12.0 },
    };
    let total = (0..rows.len()).map(|n| height(n) + ROW_GAP).sum::<f32>() - ROW_GAP;
    let y = snapped(y);
    let room = ROWS_END - y;
    let before: f32 = (0..cursor).map(|n| height(n) + ROW_GAP).sum();
    let hidden = if total > room { snapped((before + height(cursor) / 2.0 - room / 2.0).clamp(0.0, total - room)) } else { 0.0 };
    p.clipped(0.0, y, GLASS.0, room);
    let mut at = y - hidden;
    let mut seen = 0..0;
    for (n, r) in rows.iter().enumerate() {
        let h = height(n);
        if at + h > y && at < ROWS_END {
            pictures.extend(row(p, c, r, at, h, (n == cursor).then_some(&sentence[..])).map(|q| q.between(y, ROWS_END)));
            seen = if seen.is_empty() { n..n + 1 } else { seen.start..n + 1 };
        }
        at += h + ROW_GAP;
    }
    // The next ones in both directions are asked for before they show.
    for n in (seen.end..seen.end + AHEAD).chain(seen.start.saturating_sub(AHEAD)..seen.start) {
        pictures.extend(rows.get(n).and_then(|r| r.art).map(Picture::soon));
    }
    p.unclipped();
    if total > room {
        // Where this is in the whole list.
        p.rounded(834.0, y, 6.0, room, 3.0, strength(WHITE, 0.10));
        p.rounded(834.0, y + hidden / total * room, 6.0, room * room / total, 3.0, strength(solid(c.accent), 0.8));
    }
}

/// Paints the row and says where its picture goes, under the window it opens.
fn row(p: &mut Canvas, c: &Tint, r: &Row, y: f32, h: f32, sentence: Option<&[String]>) -> Option<Picture> {
    let here = sentence.is_some();
    p.rounded(LEFT, y, WIDE, h, 20.0, if here { solid(c.accent) } else { solid(c.card) });
    let fade = if r.can() { 1.0 } else if here { 0.65 } else { 0.45 };
    let ink = strength(if here { BLACK } else { TEXT }, fade);
    if let Some(art) = r.art.filter(|_| !here) {
        return Some(row_with_picture(p, c, r, art, y, ink, fade));
    }
    let picture = r.art.map(|art| {
        let at = [LEFT + LARGE_MARGIN, y + LARGE_MARGIN, WIDE - 2.0 * LARGE_MARGIN, LARGE];
        p.open(at[0], at[1], at[2], at[3], 14.0, |_, _| 1.0);
        Picture::filling(art, at)
    });
    let y = if picture.is_some() { y + LARGE_MARGIN + LARGE } else { y };
    let middle = y + ROW / 2.0;
    let (mut left, mut right) = (LEFT + 28.0, LEFT + WIDE - 28.0);
    if !r.can() {
        p.figure(figure("padlock"), left - 8.0, middle - 24.0, 48.0, 48.0, Some(rgb(ink)), ink.3);
        left += 48.0;
    }
    if let Some(color) = r.color {
        // The dot says the color of the row; over the accent it needs a dark ring.
        p.circle(left + 15.0, middle, 18.0, if here { BLACK } else { strength(WHITE, 0.15) });
        p.circle(left + 15.0, middle, 14.0, solid(color));
        left += 46.0;
    }
    let arrows = here && r.adjusts && r.can();
    if arrows {
        right -= 30.0;
        p.figure(figure("arrow"), right + 4.0, middle - 16.0, 32.0, 32.0, Some(rgb(BLACK)), 1.0);
    }
    let name = strong(LABEL, ink);
    if !r.value.is_empty() {
        let color = if here { ink } else { strength(solid(c.soft), fade) };
        let room = (right - left - 24.0 - name.width(&r.text)).max((right - left) * 0.42);
        let (value, e) = robin(38.0, color).right().fit(&r.value, room);
        centered(p, &value, right, middle, e);
        right -= e.width(&value);
        if arrows {
            right -= 36.0;
            p.figure(&flipped(figure("arrow")), right, middle - 16.0, 32.0, 32.0, Some(rgb(BLACK)), 1.0);
        }
        right -= 24.0;
    }
    let (text, e) = name.fit(&r.text, right - left);
    centered(p, &text, left, middle, e);
    for (n, l) in sentence.unwrap_or_default().iter().enumerate() {
        write_text(p, l, LEFT + 28.0, y + ROW + 24.0 + n as f32 * UNDER, robin(34.0, strength(BLACK, 0.8)));
    }
    picture
}

/// A closed row with its picture on the right, coming out of the color of the card, and the name over the value.
fn row_with_picture(p: &mut Canvas, c: &Tint, r: &Row, art: Art, y: f32, ink: Color, fade: f32) -> Picture {
    const W: f32 = 276.0;
    let x = LEFT + WIDE - W;
    // A square one has nothing behind the thing: no edge to soften.
    p.open(x, y, W, PICTURE_ROW, 20.0, |u, _| if art.square { 1.0 } else { ramp(&[(0.0, 0.0), (0.45, 1.0)], u) } * if r.can() { 1.0 } else { 0.5 });
    let (mut left, middle) = (LEFT + 28.0, y + PICTURE_ROW / 2.0);
    if !r.can() {
        p.figure(figure("padlock"), left - 8.0, middle - 24.0, 48.0, 48.0, Some(rgb(ink)), ink.3);
        left += 48.0;
    }
    if let Some(color) = r.color {
        p.circle(left + 15.0, middle, 18.0, strength(WHITE, 0.15));
        p.circle(left + 15.0, middle, 14.0, solid(color));
        left += 46.0;
    }
    let room = x + 30.0 - left;
    let (text, e) = strong(LABEL, ink).fit(&r.text, room);
    if r.value.is_empty() {
        centered(p, &text, left, middle, e);
    } else {
        write_text(p, &text, left, y + 62.0, e);
        write_within(p, &r.value, left, y + 108.0, robin(38.0, strength(solid(c.soft), fade)), room);
    }
    Picture::filling(art, [x, y, W, PICTURE_ROW])
}

/// The notice at the top of the glass: a light card with the symbol of the app (000384@92-186).
fn notice(p: &mut Canvas, c: &Tint, m: &Message) {
    let e = style(46.0, Face::Normal, 0.0, DARK);
    let lines = wrap(&m.text, e.size, e.face, 640.0);
    let height = 90.0 + (lines.len() - 1) as f32 * 58.0;
    p.rounded(LEFT - 2.0, 46.0, WIDE + 4.0, height + 4.0, 24.0, strength(BLACK, 0.5));
    p.rounded(LEFT, 48.0, WIDE, height, 22.0, LIGHT);
    let middle = 48.0 + height / 2.0;
    p.circle(98.0, middle, 30.0, if m.good { solid(shaded(c.accent, 90.0)) } else { RED });
    if m.good {
        figures::crown(p, 98.0, middle, 22.0, WHITE);
    } else {
        p.rounded(94.0, middle - 17.0, 8.0, 21.0, 4.0, WHITE);
        p.circle(98.0, middle + 13.0, 5.0, WHITE);
    }
    for (i, l) in lines.iter().enumerate() {
        write_text(p, l, 146.0, 108.0 + i as f32 * 58.0, e);
    }
}

/// The page of the name: the field on top, the letters in the middle and the button at the foot.
fn keyboard(p: &mut Canvas, c: &Tint, menu: &Menu, g: &Gang, rows: &[Row]) {
    let text = robin(SMALL, solid(c.soft));
    card(p, c, 152.0, 190.0);
    write_text(p, t("Name of the gang"), 82.0, 209.0, text);
    write_text(p, &format!("{}/{NAME_MAX}", menu.draft.chars().count()), 782.0, 209.0, text.right());
    let sizes = [60.0, 50.0, 42.0, 36.0].map(|s| strong(s, TEXT));
    let name = sizes.into_iter().find(|e| e.width(&menu.draft) <= 690.0).unwrap_or(sizes[3]);
    // When empty, the name in use today shows dimmed.
    let x = 82.0 + write_text(p, &menu.draft, 82.0, 298.0, name);
    if menu.draft.is_empty() {
        write_text(p, g.call(), 96.0, 298.0, strong(50.0, strength(TEXT, 0.3)));
    }
    p.rect(snapped(x + 4.0), 249.0, 3.0, 60.0, solid(c.accent));
    const STEP: f32 = 78.0;
    const KEY_WIDTH: f32 = 66.0;
    const TALL: f32 = 99.0;
    for (n, l) in rows.iter().enumerate() {
        let (x, line, w) = match n {
            KEY_SPACE => (LEFT, 5, 7.0 * STEP - 12.0),
            KEY_ERASE => (LEFT + 7.0 * STEP, 5, 3.0 * STEP - 12.0),
            KEY_SAVE => (LEFT, 6, WIDE),
            _ => (LEFT + (n % 10) as f32 * STEP, n / 10, KEY_WIDTH),
        };
        let y = 420.0 + line as f32 * 117.0 + if n == KEY_SAVE { 42.0 } else { 0.0 };
        let here = n == menu.cursor();
        let ink = strength(if here { BLACK } else { TEXT }, if l.can() { 1.0 } else { 0.5 });
        p.rounded(x, y, w, TALL, 18.0, solid(if here { c.accent } else { c.card }));
        let (text, e) = strong(LABEL, ink).middle().fit(&l.text, w - 16.0);
        centered(p, &text, x + w / 2.0, y + TALL / 2.0, e);
    }
}

// Placing something --------------------------------------------------------------------------------------------------------

/// The hints while the player is choosing the place of a piece of furniture, at the foot of the screen, like the game's.
pub fn paint_moving(hints: &Hints, viewport: Viewport) -> Vec<Layer> {
    let groups = [
        (t("CANCEL"), vec![hints.back], true),
        (t("PLACE"), vec![hints.accept], true),
        (t("HEIGHT"), vec![hints.tab_left, hints.tab_right], true),
        (t("ROTATE"), vec![hints.turn_left, hints.turn_right], true),
        (t("MOVE"), vec![hints.up, hints.down, hints.left, hints.right], true),
    ];
    let mut f = Sheet { scale: viewport.scale(), ready: Vec::new() };
    let (w, h) = viewport.units();
    let wide: f32 = groups.iter().map(|g| heavy(LIGHT).width(g.0) + 28.5 + g.1.len() as f32 * 30.0).sum::<f32>();
    f.layer([Part::Move; 2], w - MARGIN - 6.5 - wide, h - 1080.0 + 1012.0, wide, 50.0, |p| {
        footer_hints(p, &groups, wide, 25.0);
    });
    f.ready
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gang::*;
    use crate::lang::{speak, Lang};
    use crate::letter::CUTS;
    use crate::menu::tests::{every_screen, full, opened, Money};
    use crate::news::Line;

    const SCREEN: Viewport = Viewport { w: 1920.0, h: 1080.0 };
    const RICH: Balances = Balances { wallet: Some(1_234_567), buckme: Some(98_765_432) };

    fn hints() -> Hints {
        let d = Hint::Key(0x0D);
        Hints { accept: d, back: d, tab_left: d, tab_right: d, turn_left: d, turn_right: d, up: d, down: d, left: d, right: d }
    }
    /// A page with the conversation full.
    fn talking(screen: Screen) -> Menu {
        let mut m = opened(screen);
        m.balances = RICH;
        for (who, text) in [("Rico", "Kingfishers are coming to the Mill Station. We have about two hours, boss."), ("", "Everyone back to the headquarters"), ("Dre", "On my way."), ("Rico", "Done")] {
            m.hear(Line { who: who.into(), text: text.into() });
        }
        m
    }
    fn whole() -> Vec<Screen> {
        every_screen().into_iter().filter(|s| !s.on_phone()).chain([Screen::Keypad(0)]).collect()
    }
    /// The states that show every text of the screens.
    fn states() -> Vec<Gang> {
        let mut poor = full();
        poor.cash = 0;
        poor.stock = Stock::default();
        poor.attack = None;
        (poor.things, poor.rides) = ([None; THINGS], Vec::new());
        let mut homeless = full();
        homeless.hq = None;
        homeless.attack = Some(Attack { by: 2, place: 6, left: 0, here: true });
        let mut large = full();
        // As long as a name can be, with wide letters. One of only W's ends in an ellipsis in some places.
        large.name = "MAMMOTH COMMANDERS".into();
        assert_eq!(large.name.chars().count(), NAME_MAX);
        (large.cash, large.shelves, large.benches) = (999_999_999, 4, 2);
        large.crew.iter_mut().for_each(|m| (m.xp, m.hurt) = (u16::MAX, 0));
        vec![full(), poor, homeless, large, Gang::new(1)]
    }
    fn in_both(check: impl Fn(Lang) + Sync) {
        let check = &check;
        std::thread::scope(|s| {
            let all: Vec<_> = [Lang::English, Lang::Brazilian].map(|l| s.spawn(move || { speak(l); check(l) })).into();
            all.into_iter().for_each(|t| t.join().unwrap());
        });
    }

    #[test]
    fn every_layer_fits_the_screen_and_the_game_on_any_monitor() {
        let checks = |w: f32, h: f32| {
            let viewport = Viewport { w, h };
            let mut tables = vec![paint_moving(&hints(), viewport)];
            for g in [full(), Gang::new(1)] {
                for screen in whole() {
                    if matches!(screen, Screen::Talk(_) | Screen::TalkGun(_) | Screen::Keypad(_)) && g.crew.is_empty() {
                        continue;
                    }
                    let mut m = talking(screen);
                    for good in [true, false] {
                        m.say("Payment in progress. Try again", good);
                        tables.push(paint(&m, &g, RICH, &hints(), viewport));
                    }
                }
            }
            for layers in tables {
                // The plugin has few images for everything, and the same part twice would be the same image.
                assert!(layers.len() <= 14, "{} layers at {w}x{h}", layers.len());
                for (i, c) in layers.iter().enumerate() {
                    let [x, y, cw, ch] = c.pos;
                    assert!(x >= 0.0 && y >= 0.0 && x + cw <= w + 1.0 && y + ch <= h + 1.0, "{:?} at {w}x{h}: {:?}", c.part, c.pos);
                    assert!(layers[..i].iter().all(|o| o.part != c.part), "{:?} repeated", c.part);
                    // Up to 1.3 MB at 1440, and never more than 1 MB at 1080.
                    let maximum = if h > 1080.0 { MAXIMUM * 13 / 10 } else { MAXIMUM };
                    assert!(h > 1440.0 || c.canvas.px.len() <= maximum, "{:?} at {w}x{h} has {} KB", c.part, c.canvas.px.len() / 1024);
                }
            }
        };
        std::thread::scope(|s| {
            for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (2560.0, 1440.0), (3440.0, 1440.0), (1024.0, 768.0), (3840.0, 2160.0)] {
                s.spawn(move || checks(w, h));
            }
        });
    }

    /// What is seen when the game draws the layers over a plain background. The first and the last row of each image
    /// come out blended with black, half and half, in color and in alpha.
    fn in_game(c: &[Layer], scanlines: usize, k: f32, background: f32) -> Vec<f32> {
        let w = c[0].canvas.w;
        let mut q = vec![background; w * scanlines * 3];
        for c in c {
            let from = (c.pos[1] / k).round() as usize;
            for y in 0..c.canvas.h {
                let whole = if y == 0 || y + 1 == c.canvas.h { 0.5 } else { 1.0 };
                for x in 0..w {
                    let p = &c.canvas.px[(y * w + x) * 4..][..4];
                    let a = p[3] as f32 / 255.0 * whole;
                    for i in 0..3 {
                        let v = &mut q[((from + y) * w + x) * 3 + i];
                        *v += (p[i] as f32 * whole - *v) * a;
                    }
                }
            }
        }
        q
    }
    /// The biggest difference between the pieces and the whole image, over black and over white, not counting the
    /// outer edges.
    fn seam(c: &[Layer], whole: Canvas, k: f32) -> f32 {
        let (w, h) = (whole.w, whole.h);
        let only = [Layer { part: Part::List, pos: [0.0; 4], checksum: 0, canvas: whole, pictures: Vec::new() }];
        let mut worst = 0.0f32;
        for background in [0.0, 255.0] {
            let (a, b) = (in_game(c, h, k, background), in_game(&only, h, k, background));
            let inside = w * 3..(h - 1) * w * 3;
            worst = a[inside.clone()].iter().zip(&b[inside]).map(|(a, b)| (a - b).abs()).fold(worst, f32::max);
        }
        worst
    }

    #[test]
    fn the_seams_are_invisible() {
        let mut t = Canvas::new(880.0, 560.0, 1.0);
        t.per_pixel(0.0, 200.0, 880.0, 160.0, |u, v| strength(LIGHT, row_gradient(u, v)));
        let (mut f, backup) = (Sheet { scale: 1.0, ready: Vec::new() }, t.band(0, t.h));
        f.put([Part::List, Part::ListBottom], [0.0, 0.0, 880.0, 560.0], t);
        assert_eq!(f.ready.len(), 2);
        assert!(seam(&f.ready, backup, 1.0) <= 3.0);
        // The photo, where each pixel of it is one of the screen.
        let (whole, [x, y, w, k]) = framed_photo((6, 0), SCREEN).unwrap();
        assert_eq!(((whole.w, whole.h), k, [x, y, w]), (photos::SIZE, 1.0, [560.0, 158.0, 1328.0]));
        let mut c = photo_layers((6, 0), SCREEN);
        assert_eq!(c.len(), 4);
        c.iter_mut().for_each(|c| c.pos[1] -= y);
        assert!(seam(&c, whole, 1.0) <= 3.0);
    }

    #[test]
    fn the_pieces_are_still_together_for_the_plugin() {
        // The plugin only joins two when one ends where the other starts, with a tolerance of 0.4% of the width.
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1280.0, 720.0), (2560.0, 1440.0), (3440.0, 1440.0), (3840.0, 2160.0)] {
            for screen in [Screen::Places, Screen::Piece(Thing::Safe), Screen::Home] {
                let c = paint(&talking(screen), &full(), RICH, &hints(), Viewport { w, h });
                for (a, b) in [(Part::List, Part::ListBottom), (Part::GlassTop, Part::GlassBottom), (PHOTO[0], PHOTO[1]), (PHOTO[1], PHOTO[2]), (PHOTO[2], PHOTO[3])] {
                    let finds = |p: Part| c.iter().position(|c| c.part == p);
                    if let (Some(a), Some(b)) = (finds(a), finds(b)) {
                        assert_eq!(b, a + 1, "the next one comes right after, on top");
                        let (p, q) = (c[a].pos, c[b].pos);
                        assert!(p[0] == q[0] && p[2] == q[2], "{screen:?} at {w}x{h}: {p:?} and {q:?}");
                        let enters = p[1] + p[3] - q[1];
                        assert!(enters > 0.0 && enters <= p[2] * 0.004, "{screen:?} at {w}x{h}: {enters} goes into {}", p[2]);
                    }
                }
            }
        }
    }

    #[test]
    fn no_text_is_cut_in_english_or_in_portuguese() {
        in_both(|lang| {
            for g in states() {
                for screen in every_screen() {
                    let start = talking(screen);
                    let rows = start.rows(&g).len();
                    for tab in 0..start.view(&g).tabs.len().max(1) {
                        let (mut m, mut g) = (start.clone(), g.clone());
                        (0..tab).for_each(|_| { m.press(Button::TabRight, &mut g, &mut Money(0)); });
                        // Only the chosen row shows its sentence.
                        for _ in 0..if screen.on_phone() || matches!(screen, Screen::Places | Screen::Name) { 1 } else { rows } {
                            paint(&m, &g, RICH, &hints(), Viewport { w: 640.0, h: 360.0 });
                            m.press(Button::Down, &mut g, &mut Money(0));
                        }
                    }
                }
            }
            let cuts = CUTS.with(|c| c.borrow().clone());
            assert!(cuts.is_empty(), "{}: {cuts:#?}", lang.code());
            let moving = &paint_moving(&hints(), Viewport { w: 1280.0, h: 1080.0 })[0];
            assert!(moving.pos[0] >= MARGIN, "{}: the hints start at {}", lang.code(), moving.pos[0]);
        });
    }

    /// The chosen row is always whole on the glass, whatever the page and the row.
    #[test]
    fn the_chosen_row_is_always_in_sight() {
        for g in [full(), Gang::new(1)] {
            for screen in every_screen().into_iter().filter(|s| s.on_phone() && *s != Screen::Name) {
                let mut m = talking(screen);
                for _ in 0..m.rows(&g).len() {
                    let layers = paint(&m, &g, RICH, &hints(), SCREEN);
                    let accent = tint(&g).accent;
                    // The filled row, on the column right after its rounded corner.
                    let filled = layers.iter().filter(|l| l.part != Part::Under).flat_map(|l| l.canvas.px.chunks(576 * 4).map(|line| &line[45 * 4..45 * 4 + 4]))
                        .filter(|c| **c == [accent.0, accent.1, accent.2, 255]).count();
                    assert!(filled as f32 >= ROW * 2.0 / 3.0 - 2.0, "{screen:?}, row {}: {filled}", m.cursor());
                    m.press(Button::Down, &mut g.clone(), &mut Money(0));
                }
            }
        }
    }

    #[test]
    fn texts_do_not_overlap() {
        let g = full();
        for screen in whole() {
            let mut m = talking(screen);
            m.say("Done", true);
            let c = paint(&m, &g, RICH, &hints(), SCREEN);
            let text: Vec<_> = c.iter().filter(|c| c.part != Part::Background).collect();
            for (i, a) in text.iter().enumerate() {
                for b in &text[..i] {
                    // The two halves of the list go into each other, and so do the bands of the photo. Only what the mod has
                    // to say goes over the photo, for a moment.
                    let of_photo = |p: Part| PHOTO.contains(&p);
                    if (a.part, b.part) == (Part::ListBottom, Part::List) || of_photo(b.part) && (of_photo(a.part) || a.part == Part::Message) {
                        continue;
                    }
                    let (p, q) = (a.pos, b.pos);
                    let crosses = p[0] < q[0] + q[2] && q[0] < p[0] + p[2] && p[1] < q[1] + q[3] && q[1] < p[1] + p[3];
                    assert!(!crosses, "{screen:?}: {:?} {p:?} covers {:?} {q:?}", a.part, b.part);
                }
            }
        }
    }

    #[test]
    fn moving_the_cursor_changes_only_what_it_must() {
        let mut g = full();
        let mut m = talking(Screen::Place(30));
        let before = paint(&m, &g, RICH, &hints(), SCREEN);
        m.press(Button::Down, &mut g, &mut Money(0));
        for c in paint(&m, &g, RICH, &hints(), SCREEN) {
            let a = before.iter().find(|a| a.part == c.part).unwrap();
            assert_eq!(a.checksum != c.checksum, matches!(c.part, Part::List | Part::Buttons), "{:?}", c.part);
        }
    }

    #[test]
    fn the_rotated_gradient_matches_the_games() {
        // On the highlighted row, the filled part ends near x 295 at the top and 260 at the bottom (capture 130s).
        let end = |v: f32| (0..488).find(|x| row_gradient(*x as f32 / 488.0, v) >= 0.5).unwrap() as f32 + 32.0;
        assert!((end(0.0) - 296.0).abs() < 4.0 && (end(1.0) - 256.0).abs() < 6.0, "{} and {}", end(0.0), end(1.0));
        assert!((row_gradient(1.0, 1.0) - 1.0).abs() < 0.001 && row_gradient(0.0, 0.0).abs() < 0.001);
        assert!(veil(860.0 / 1920.0, 0.03) < 0.05 && veil(0.0, 0.5) == 1.0);
    }

    #[test]
    fn the_letters_can_be_read_over_every_color_of_the_gang() {
        for color in 0..crate::data::COLORS.len() as u8 {
            let mut g = full();
            g.color = color;
            let c = tint(&g);
            assert!(light_of(c.accent) >= 129.0 && light_of(c.card) < 60.0 && light_of(c.top) < 50.0, "color {color}");
            assert!(light_of(shaded(c.accent, 104.0)) < 106.0 && light_of(c.soft) > 150.0, "color {color}");
        }
    }

    #[test]
    fn the_phone_glass_is_fully_opaque_and_covers_everything() {
        let checks = |c: Vec<Layer>, name: &str| {
            assert_eq!(c.iter().map(|c| (c.part, c.pos, c.canvas.w, c.canvas.h)).collect::<Vec<_>>(),
                [(Part::Under, [0.0, 0.0, 1.0, 1.0], 16, 16), (Part::GlassTop, [0.0, 0.0, 1.0, 516.0 / 1024.0], 576, 516), (Part::GlassBottom, [0.0, 0.5, 1.0, 0.5], 576, 512)]);
            assert!(c[0].canvas.px.chunks(4).all(|p| p[3] == 255 && p == &c[0].canvas.px[..4]), "{name}: the color under the glass is one, and solid");
            // Only at the pictures of the game there is a window, and the color under it.
            assert!(c[0].pictures.is_empty() && c[2].pictures.is_empty());
            let windows: Vec<[f32; 4]> = c[1].pictures.iter().map(|x| x.pos).filter(|q| q[2] > 0.0).collect();
            let has_window = |line: usize| {
                let y = (line as f32 + 0.5) / 1024.0;
                windows.iter().any(|q| y > q[1] - 0.003 && y < q[1] + q[3] + 0.003)
            };
            for (n, l) in [(0, &c[1]), (512, &c[2])] {
                for (y, line) in l.canvas.px.chunks(576 * 4).enumerate() {
                    let solid = line.chunks(4).all(|p| p[3] == 255);
                    let edge = n > 0 && y == 0;
                    assert!(if edge { line.chunks(4).all(|p| p[3] == 0) } else { solid || has_window(n + y) }, "{name}: line {} lets what is underneath show", n + y);
                }
            }
            for q in windows {
                assert!(q[0] >= 0.0 && q[1] >= 0.0 && q[0] + q[2] <= 1.0 && q[1] + q[3] <= 1.0, "{name}: picture outside the glass: {q:?}");
            }
        };
        for g in [full(), Gang::new(1)] {
            for screen in every_screen().into_iter().filter(|s| s.on_phone()) {
                let mut m = talking(screen);
                m.say("Payment in progress. Try again", false);
                checks(paint(&m, &g, RICH, &hints(), SCREEN), &format!("{screen:?}"));
            }
            checks(paint_splash(&g), "opening");
        }
    }
}
