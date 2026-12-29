//! The drawing of the screens: an RGBA image painted here and sent ready to the game. Outlines with a soft edge.

pub type Color = (u8, u8, u8, f32);

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    /// RGBA, from top to bottom, with the color not multiplied by the alpha.
    pub px: Vec<u8>,
    /// Image pixels per screen unit (the screen is 1080 units tall).
    pub scale: f32,
    clip: (f32, f32, f32, f32),
}

/// A finished image, with the color not multiplied by the alpha.
pub struct Figure {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

/// A path in image pixels. It adds up the covered area in each pixel, the way fonts do.
#[derive(Default)]
pub struct Contour {
    rows: Vec<[f32; 4]>,
    origin_point: (f32, f32),
    end: (f32, f32),
}

impl Contour {
    pub fn moving(&mut self, x: f32, y: f32) {
        self.close();
        self.origin_point = (x, y);
        self.end = (x, y);
    }
    pub fn row(&mut self, x: f32, y: f32) {
        self.rows.push([self.end.0, self.end.1, x, y]);
        self.end = (x, y);
    }
    pub fn curve(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (x0, y0) = self.end;
        let deviation = ((x0 - 2.0 * cx + x).abs() + (y0 - 2.0 * cy + y).abs()).sqrt();
        let n = (deviation * 1.6).ceil().clamp(1.0, 24.0) as i32;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.row(u * u * x0 + 2.0 * u * t * cx + t * t * x, u * u * y0 + 2.0 * u * t * cy + t * t * y);
        }
    }
    pub fn close(&mut self) {
        if self.end != self.origin_point {
            self.rows.push([self.end.0, self.end.1, self.origin_point.0, self.origin_point.1]);
            self.end = self.origin_point;
        }
    }
    /// Rounded rectangle; `reversed` opens a hole in what was already drawn.
    pub fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, reversed: bool) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let mut points = Vec::new();
        let n = if r < 0.3 { 0 } else { (r.sqrt() * 2.5).ceil() as i32 + 1 };
        for (cx, cy, a0) in [(x + w - r, y + r, -90.0f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0), (x + r, y + r, 180.0)] {
            for i in 0..=n {
                let a = (a0 + if n == 0 { 0.0 } else { 90.0 * i as f32 / n as f32 }).to_radians();
                points.push((cx + r * a.cos(), cy + r * a.sin()));
            }
        }
        if reversed {
            points.reverse();
        }
        self.polygon(&points);
    }
    pub fn polygon(&mut self, points: &[(f32, f32)]) {
        self.moving(points[0].0, points[0].1);
        for p in &points[1..] {
            self.row(p.0, p.1);
        }
        self.close();
    }
}

impl Canvas {
    pub fn new(width: f32, height: f32, scale: f32) -> Self {
        let (w, h) = ((width * scale).round().max(1.0) as usize, (height * scale).round().max(1.0) as usize);
        Canvas { w, h, px: vec![0; w * h * 4], scale, clip: (0.0, 0.0, w as f32, h as f32) }
    }

    /// Only paints inside this rectangle, until `unclip`.
    pub fn clipped(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let e = self.scale;
        self.clip = ((x * e).max(0.0), (y * e).max(0.0), ((x + w) * e).min(self.w as f32), ((y + h) * e).min(self.h as f32));
    }
    pub fn unclipped(&mut self) {
        self.clip = (0.0, 0.0, self.w as f32, self.h as f32);
    }

    fn point(&mut self, i: usize, c: (u8, u8, u8), a: f32) {
        blend(&mut self.px[i * 4..i * 4 + 4], c, a);
    }

    /// Paints a path with one color, or with a gradient from top to bottom or from left to right.
    pub fn paint(&mut self, contour: &mut Contour, tone: &Paint) {
        self.paint_at(contour, tone, (0.0, 0.0, 1.0, 1.0));
    }

    /// `over` is the rectangle the gradient spreads over.
    fn paint_at(&mut self, contour: &mut Contour, tone: &Paint, at: (f32, f32, f32, f32)) {
        contour.close();
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for l in &contour.rows {
            x0 = x0.min(l[0]).min(l[2]);
            x1 = x1.max(l[0]).max(l[2]);
            y0 = y0.min(l[1]).min(l[3]);
            y1 = y1.max(l[1]).max(l[3]);
        }
        let r = self.clip;
        let (ex, ey) = (x0.max(r.0).floor(), y0.max(r.1).floor());
        let (fx, fy) = (x1.min(r.2).ceil(), y1.min(r.3).ceil());
        if contour.rows.is_empty() || fx <= ex || fy <= ey {
            return;
        }
        let (w, h) = ((fx - ex) as usize, (fy - ey) as usize);
        let mut area = vec![0.0f32; (w + 2) * h];
        for l in &contour.rows {
            add_area(&mut area, w, h, l[0] - ex, l[1] - ey, l[2] - ex, l[3] - ey);
        }
        for y in 0..h {
            let mut checksum = 0.0;
            let scanline = &area[y * (w + 2)..(y + 1) * (w + 2)];
            let ty = (ey + y as f32 + 0.5 - at.1) / at.3;
            for (x, part) in scanline[..w].iter().enumerate() {
                checksum += part;
                let covers = checksum.abs().min(1.0);
                if covers > 0.004 {
                    let (color, a) = tone.at((ex + x as f32 + 0.5 - at.0) / at.2, ty);
                    self.point((ey as usize + y) * self.w + ex as usize + x, color, covers * a);
                }
            }
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        self.rounded(x, y, w, h, 0.0, color);
    }
    pub fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
        self.tone(x, y, w, h, r, &Paint::Solid(color));
    }
    pub fn tone(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, tone: &Paint) {
        let e = self.scale;
        let (mut x, mut y, mut w, mut h, r) = (x * e, y * e, w * e, h * e, r * e);
        let large = w * h > 6_000.0 && h > 2.0 * r + 4.0;
        if large {
            // Large shape: edges on the exact pixel, and only the ends go through the soft edge math.
            let (fx, fy) = ((x + w).round(), (y + h).round());
            (x, y) = (x.round(), y.round());
            (w, h) = (fx - x, fy - y);
        }
        let mut c = Contour::default();
        c.rounded(x, y, w, h, r, false);
        if !large {
            self.paint_at(&mut c, tone, (x, y, w, h));
            return;
        }
        let (r0, r1) = (y + r.ceil(), y + h - r.ceil());
        let before = self.clip;
        if r > 0.0 {
            self.clip = (before.0, before.1, before.2, before.3.min(r0));
            self.paint_at(&mut c, tone, (x, y, w, h));
            self.clip = (before.0, before.1.max(r1), before.2, before.3);
            self.paint_at(&mut c, tone, (x, y, w, h));
            self.clip = before;
        }
        let (x0, x1) = (x.max(before.0) as usize, (x + w).min(before.2).max(0.0) as usize);
        for py in r0.max(before.1) as usize..r1.min(before.3).max(0.0) as usize {
            let ty = (py as f32 + 0.5 - y) / h;
            let scanline = py * self.w;
            if let Paint::Across(..) = tone {
                for px in x0..x1 {
                    let (color, a) = tone.at((px as f32 + 0.5 - x) / w, ty);
                    self.point(scanline + px, color, a);
                }
            } else if x0 < x1 {
                let (color, a) = tone.at(0.0, ty);
                let solid = [color.0, color.1, color.2, (a * 255.0 + 0.5) as u8];
                for p in self.px[(scanline + x0) * 4..(scanline + x1) * 4].chunks_exact_mut(4) {
                    if p[3] == 0 || solid[3] == 255 {
                        p.copy_from_slice(&solid);
                    } else {
                        blend(p, color, a);
                    }
                }
            }
        }
    }
    pub fn frame_box(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, thickness: f32, color: Color) {
        let e = self.scale;
        let g = thickness * e;
        let mut c = Contour::default();
        c.rounded(x * e, y * e, w * e, h * e, r * e, false);
        c.rounded(x * e + g, y * e + g, w * e - 2.0 * g, h * e - 2.0 * g, r * e - g, true);
        self.paint(&mut c, &Paint::Solid(color));
    }
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, color: Color) {
        self.rounded(cx - r, cy - r, 2.0 * r, 2.0 * r, r, color);
    }
    pub fn polygon(&mut self, points: &[(f32, f32)], color: Color) {
        let e = self.scale;
        let mut c = Contour::default();
        c.polygon(&points.iter().map(|p| (p.0 * e, p.1 * e)).collect::<Vec<_>>());
        self.paint(&mut c, &Paint::Solid(color));
    }
    /// A polyline with the same thickness from start to end.
    pub fn risk(&mut self, points: &[(f32, f32)], thickness: f32, color: Color) {
        for pair in points.windows(2) {
            let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
            let d = ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt().max(0.001);
            let (nx, ny) = (-(y2 - y1) / d * thickness / 2.0, (x2 - x1) / d * thickness / 2.0);
            self.polygon(&[(x1 + nx, y1 + ny), (x2 + nx, y2 + ny), (x2 - nx, y2 - ny), (x1 - nx, y1 - ny)], color);
        }
    }
    /// Paints each pixel of this rectangle with the color the function gives for its place, from 0 to 1 both ways.
    pub fn per_pixel(&mut self, x: f32, y: f32, w: f32, h: f32, color: impl Fn(f32, f32) -> Color) {
        let e = self.scale;
        let (x0, y0, x1, y1) = ((x * e).round().max(0.0), (y * e).round().max(0.0), ((x + w) * e).round(), ((y + h) * e).round());
        for py in y0 as usize..(y1 as usize).min(self.h) {
            for px in x0 as usize..(x1 as usize).min(self.w) {
                let c = color((px as f32 + 0.5 - x * e) / (w * e), (py as f32 + 0.5 - y * e) / (h * e));
                self.point(py * self.w + px, (c.0, c.1, c.2), c.3);
            }
        }
    }
    /// Opens a rounded window in what is already painted: what is under the image shows through it, as much as the
    /// function says for each place, from 0 to 1 both ways. The color stays, only the alpha changes.
    pub fn open(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, strength: impl Fn(f32, f32) -> f32) {
        let e = self.scale;
        let (x, y, w, h, r) = ((x * e).round(), (y * e).round(), (w * e).round(), (h * e).round(), r * e);
        let c = self.clip;
        for py in y.max(c.1) as usize..(y + h).min(c.3).max(0.0) as usize {
            for px in x.max(c.0) as usize..(x + w).min(c.2).max(0.0) as usize {
                let (dx, dy) = (px as f32 + 0.5 - x, py as f32 + 0.5 - y);
                // How far outside the rounded edge this pixel is.
                let (qx, qy) = ((dx - w / 2.0).abs() - w / 2.0 + r, (dy - h / 2.0).abs() - h / 2.0 + r);
                let out = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
                let covers = (0.5 - out).clamp(0.0, 1.0) * strength(dx / w, dy / h).clamp(0.0, 1.0);
                let a = &mut self.px[(py * self.w + px) * 4 + 3];
                *a = (*a as f32 * (1.0 - covers) + 0.5) as u8;
            }
        }
    }
    /// Copies a figure into this rectangle by averaging its pixels. `tint` multiplies its color, as the game does: the
    /// white icon takes the color and the black outline stays black. `strength` is the alpha.
    pub fn figure(&mut self, f: &Figure, x: f32, y: f32, w: f32, h: f32, painted: Option<(u8, u8, u8)>, strength: f32) {
        let e = self.scale;
        let (x0, y0, w, h) = ((x * e).round(), (y * e).round(), (w * e).round().max(1.0), (h * e).round().max(1.0));
        let (kx, ky) = (f.w as f32 / w, f.h as f32 / h);
        let (nx, ny) = (kx.ceil().clamp(2.0, 8.0) as usize, ky.ceil().clamp(2.0, 8.0) as usize);
        let r = self.clip;
        for j in 0..h as usize {
            let py = y0 + j as f32;
            if py < r.1 || py >= r.3 {
                continue;
            }
            for i in 0..w as usize {
                let px = x0 + i as f32;
                if px < r.0 || px >= r.2 {
                    continue;
                }
                let (mut s, mut sum_alpha) = ([0.0f32; 3], 0.0);
                for b in 0..ny {
                    let v = (((j as f32 + (b as f32 + 0.5) / ny as f32) * ky) as usize).min(f.h - 1);
                    for a in 0..nx {
                        let u = (((i as f32 + (a as f32 + 0.5) / nx as f32) * kx) as usize).min(f.w - 1);
                        let c = &f.px[(v * f.w + u) * 4..][..4];
                        let alpha = c[3] as f32 / 255.0;
                        sum_alpha += alpha;
                        for (s, c) in s.iter_mut().zip(c) {
                            *s += *c as f32 * alpha;
                        }
                    }
                }
                if sum_alpha > 0.01 {
                    let k = painted.unwrap_or((255, 255, 255));
                    let m = |s: f32, k: u8| (s / sum_alpha * k as f32 / 255.0 + 0.5) as u8;
                    let c = (m(s[0], k.0), m(s[1], k.1), m(s[2], k.2));
                    self.point(py as usize * self.w + px as usize, c, sum_alpha / (nx * ny) as f32 * strength);
                }
            }
        }
    }
    /// The rows from `from` to `to`, in an image of their own.
    pub fn band(&self, from: usize, until: usize) -> Canvas {
        Canvas { w: self.w, h: until - from, px: self.px[from * self.w * 4..until * self.w * 4].to_vec(), scale: self.scale, clip: (0.0, 0.0, self.w as f32, (until - from) as f32) }
    }

    /// Copies an image of gray and alpha, resizing it by averaging the pixels. `light` darkens the whole image.
    pub fn paste(&mut self, gray: &[u8], alpha: &[u8], side: usize, x: f32, y: f32, text_size: f32, brightness: f32) {
        let e = self.scale;
        let (x0, y0, d) = ((x * e).round(), (y * e).round(), (text_size * e).round().max(1.0));
        let k = side as f32 / d;
        for j in 0..d as usize {
            for i in 0..d as usize {
                let (mut sc, mut sum_alpha, mut n) = (0.0, 0.0, 0.0);
                for sy in 0..3 {
                    for sx in 0..3 {
                        let u = ((i as f32 + (sx as f32 + 0.5) / 3.0) * k) as usize;
                        let v = ((j as f32 + (sy as f32 + 0.5) / 3.0) * k) as usize;
                        let p = v.min(side - 1) * side + u.min(side - 1);
                        let a = alpha[p] as f32 / 255.0;
                        sum_alpha += a;
                        sc += gray[p] as f32 * a;
                        n += 1.0;
                    }
                }
                let (px, py) = (x0 as isize + i as isize, y0 as isize + j as isize);
                if sum_alpha > 0.01 && px >= 0 && py >= 0 && (px as usize) < self.w && (py as usize) < self.h {
                    let c = (sc / sum_alpha * brightness) as u8;
                    self.point(py as usize * self.w + px as usize, (c, c, c), sum_alpha / n);
                }
            }
        }
    }
}

fn blend(p: &mut [u8], c: (u8, u8, u8), a: f32) {
    if a >= 0.999 {
        p.copy_from_slice(&[c.0, c.1, c.2, 255]);
        return;
    }
    let below = p[3] as f32 / 255.0;
    let total = a + below * (1.0 - a);
    if total <= 0.0 {
        return;
    }
    let k = a / total;
    for (v, n) in p.iter_mut().zip([c.0, c.1, c.2]) {
        *v = (*v as f32 + (n as f32 - *v as f32) * k + 0.5) as u8;
    }
    p[3] = (total * 255.0 + 0.5) as u8;
}

pub enum Paint {
    Solid(Color),
    /// From top to bottom.
    Downward(Color, Color),
    /// From left to right.
    Across(Color, Color),
}

impl Paint {
    fn at(&self, x: f32, y: f32) -> ((u8, u8, u8), f32) {
        let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        let (a, b, t) = match self {
            Paint::Solid(c) => return ((c.0, c.1, c.2), c.3),
            Paint::Downward(a, b) => (a, b, y),
            Paint::Across(a, b) => (a, b, x),
        };
        let m = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * t + 0.5) as u8;
        ((m(a.0, b.0), m(a.1, b.1), m(a.2, b.2)), a.3 + (b.3 - a.3) * t)
    }
}

/// Adds to each pixel the area to the right of the line. What goes past the side edges counts on the edge.
fn add_area(area: &mut [f32], w: usize, h: usize, x0: f32, y0: f32, x1: f32, y1: f32) {
    if y0 == y1 {
        return;
    }
    let (sign, x0, y0, x1, y1) = if y0 < y1 { (1.0, x0, y0, x1, y1) } else { (-1.0, x1, y1, x0, y0) };
    let slope = (x1 - x0) / (y1 - y0);
    let limit = w as f32;
    let mut y = y0.max(0.0);
    let mut x = x0 + (y - y0) * slope;
    while y < y1.min(h as f32) {
        let row = y as usize;
        let nxt = (row as f32 + 1.0).min(y1);
        let xn = x0 + (nxt - y0) * slope;
        let d = (nxt - y) * sign;
        let (a, b) = if x < xn { (x, xn) } else { (xn, x) };
        let (a, b) = (a.clamp(0.0, limit), b.clamp(0.0, limit));
        let scanline = &mut area[row * (w + 2)..(row + 1) * (w + 2)];
        let (ia, ib) = (a as usize, b.ceil() as usize);
        if ib <= ia + 1 {
            let middle = (a + b) / 2.0 - ia as f32;
            scanline[ia] += d * (1.0 - middle);
            scanline[ia + 1] += d * middle;
        } else {
            // The line crosses several pixels in this row: each one gets the area to its right, minus what was already
            // added.
            let per_x = 1.0 / (b - a);
            let mut before = 0.0;
            for i in ia..ib {
                let (lft, dir) = (a.max(i as f32), b.min(i as f32 + 1.0));
                let until = (dir - a) * per_x;
                let area = (before + until) / 2.0 * (dir - lft) + (i as f32 + 1.0 - dir) * until;
                scanline[i] += d * (area - before);
                scanline[i + 1] += d * (until - area);
                before = until;
            }
        }
        y = nxt;
        x = xn;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Color = (255, 255, 255, 1.0);

    fn alpha_sum(t: &Canvas) -> f32 {
        t.px.chunks(4).map(|p| p[3] as f32 / 255.0).sum()
    }

    #[test]
    fn painted_area_is_the_area_of_the_shape() {
        let cases: [(&str, Box<dyn Fn(&mut Canvas)>, f32); 5] = [
            ("fractional rectangle", Box::new(|t| t.rect(10.25, 5.5, 30.5, 20.25, WHITE)), 30.5 * 20.25),
            ("circle", Box::new(|t| t.circle(50.0, 50.0, 30.0, WHITE)), std::f32::consts::PI * 900.0),
            ("triangle", Box::new(|t| t.polygon(&[(5.0, 5.0), (95.0, 20.0), (30.0, 90.0)], WHITE)), (90.0 * 85.0 - 25.0 * 15.0) / 2.0),
            ("flat line", Box::new(|t| t.risk(&[(3.0, 40.0), (97.0, 43.0)], 2.0, WHITE)), (94.0f32 * 94.0 + 9.0).sqrt() * 2.0),
            ("frame", Box::new(|t| t.frame_box(10.0, 10.0, 50.0, 40.0, 0.0, 3.0, WHITE)), 2000.0 - 44.0 * 34.0),
        ];
        for (name, paint, correct) in cases {
            let mut t = Canvas::new(100.0, 100.0, 1.0);
            paint(&mut t);
            let succeeded = alpha_sum(&t);
            assert!((succeeded - correct).abs() < correct * 0.012 + 1.0, "{name}: {succeeded} instead of {correct}");
        }
    }

    #[test]
    fn a_big_shape_has_the_right_area_and_the_whole_gradient() {
        let mut t = Canvas::new(300.0, 200.0, 1.0);
        t.rounded(10.0, 10.0, 250.0, 150.0, 20.0, WHITE);
        let correct = 250.0 * 150.0 - (4.0 - std::f32::consts::PI) * 400.0;
        assert!((alpha_sum(&t) - correct).abs() < 60.0, "{} instead of {correct}", alpha_sum(&t));
        let mut t = Canvas::new(100.0, 200.0, 1.0);
        t.tone(0.0, 0.0, 100.0, 200.0, 8.0, &Paint::Downward((0, 0, 0, 1.0), (200, 200, 200, 1.0)));
        let at = |y: usize| t.px[(y * 100 + 50) * 4] as i32;
        for (y, v) in [(2, 2), (50, 50), (100, 100), (197, 197)] {
            assert!((at(y) - v).abs() <= 2, "row {y}: {} instead of {v}", at(y));
        }
    }

    #[test]
    fn nothing_leaks_out_or_streaks_the_whole_line() {
        let mut t = Canvas::new(60.0, 60.0, 1.0);
        t.polygon(&[(-40.0, 10.0), (90.0, 12.0), (20.0, 80.0)], WHITE);
        t.circle(-5.0, 30.0, 12.0, WHITE);
        assert_eq!(t.px.len(), 60 * 60 * 4);
        let mut t = Canvas::new(60.0, 60.0, 1.0);
        t.polygon(&[(10.0, 10.0), (50.0, 14.0), (12.0, 40.0)], WHITE);
        for y in 0..60 {
            assert_eq!(t.px[(y * 60 + 55) * 4 + 3], 0, "paint left over on the right in row {y}");
            assert_eq!(t.px[(y * 60 + 4) * 4 + 3], 0, "and on the left in row {y}");
        }
    }

    #[test]
    fn a_smaller_figure_keeps_its_color_and_squeezing_keeps_the_average() {
        let mut px = Vec::new();
        for i in 0..64 {
            px.extend(if i % 8 < 4 { [200u8, 100, 50, 255] } else { [0, 0, 0, 0] });
        }
        let f = Figure { w: 8, h: 8, px };
        let mut t = Canvas::new(10.0, 10.0, 1.0);
        t.figure(&f, 2.0, 2.0, 4.0, 4.0, None, 1.0);
        assert_eq!(&t.px[(3 * 10 + 2) * 4..][..4], &[200, 100, 50, 255]);
        assert!((alpha_sum(&t) - 8.0).abs() < 0.1, "{}", alpha_sum(&t));
        // The color multiplies, as in the game: the white of the figure becomes the color and the black outline stays
        // black.
        t.figure(&Figure { w: 2, h: 1, px: vec![255, 255, 255, 255, 0, 0, 0, 255] }, 2.0, 2.0, 2.0, 1.0, Some((9, 90, 200)), 1.0);
        assert_eq!(&t.px[(2 * 10 + 2) * 4..][..8], &[9, 90, 200, 255, 0, 0, 0, 255]);
        let mut t = Canvas::new(4.0, 9.0, 1.0);
        t.rect(0.0, 0.0, 4.0, 9.0, (10, 20, 30, 1.0));
        t.rect(0.0, 0.0, 4.0, 3.0, (110, 20, 30, 1.0));
        let f = t.band(2, 9);
        assert_eq!((f.w, f.h, &f.px[..4], &f.px[16..20]), (4, 7, &[110, 20, 30, 255][..], &[10, 20, 30, 255][..]));
    }

    #[test]
    fn clipping_works() {
        let mut t = Canvas::new(40.0, 40.0, 2.0);
        t.clipped(10.0, 10.0, 10.0, 10.0);
        t.rect(0.0, 0.0, 40.0, 40.0, WHITE);
        assert_eq!(alpha_sum(&t), 400.0);
        t.unclipped();
        t.rect(0.0, 0.0, 40.0, 40.0, WHITE);
        assert_eq!(alpha_sum(&t), 6400.0);
    }

    #[test]
    fn a_window_opens_with_round_corners_and_keeps_the_color() {
        let mut t = Canvas::new(60.0, 40.0, 1.0);
        t.rect(0.0, 0.0, 60.0, 40.0, (200, 100, 50, 1.0));
        t.clipped(0.0, 0.0, 60.0, 30.0);
        t.open(10.0, 10.0, 40.0, 25.0, 8.0, |_, _| 1.0);
        let at = |x: usize, y: usize| t.px[(y * 60 + x) * 4 + 3];
        assert_eq!((at(30, 20), at(9, 20), at(10, 10), at(30, 9), at(30, 29), at(30, 31)), (0, 255, 255, 255, 0, 255));
        assert!((1..255).contains(&at(12, 12)), "{}", at(12, 12));
        assert!(t.px.chunks(4).all(|p| p[..3] == [200, 100, 50]));
        // The hole is the shape itself: 20 of its rows are in sight, with the two round corners at the top.
        assert!((2400.0 - alpha_sum(&t) - (800.0 - (4.0 - std::f32::consts::PI) * 32.0)).abs() < 3.0, "{}", alpha_sum(&t));
        t.open(10.0, 10.0, 40.0, 25.0, 0.0, |u, _| u * 0.5);
        assert!(t.px[(12 * 60 + 48) * 4 + 3] < 140 && t.px[(28 * 60 + 5) * 4 + 3] == 255);
    }

    #[test]
    fn a_translucent_color_blends_without_darkening_the_edge() {
        let mut t = Canvas::new(4.0, 4.0, 1.0);
        t.rect(0.0, 0.0, 4.0, 4.0, (200, 100, 50, 0.5));
        assert_eq!(&t.px[..4], &[200, 100, 50, 128]);
        t.rect(0.0, 0.0, 4.0, 4.0, (0, 0, 0, 0.5));
        assert!(t.px[3] > 188 && t.px[0] < 80 && t.px[0] > 55, "{:?}", &t.px[..4]);
    }
}
