//! Reads the photos of the places: baseline JPEG, as ferramentas/fotos.py writes them (8 bits, three colors, no
//! restart). Anything else is refused.

use crate::canvas::Figure;

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22,
    15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// For each 16 next bits, the length of the code and its symbol.
struct Codes(Vec<(u8, u8)>);

impl Codes {
    fn new(counts: &[u8], symbols: &[u8]) -> Option<Self> {
        let mut table = vec![(0, 0); 1 << 16];
        let (mut code, mut k) = (0usize, 0);
        for (i, n) in counts.iter().enumerate() {
            let length = i + 1;
            for _ in 0..*n {
                let from = code << (16 - length);
                table.get_mut(from..from + (1 << (16 - length)))?.fill((length as u8, *symbols.get(k)?));
                (code, k) = (code + 1, k + 1);
            }
            code <<= 1;
        }
        Some(Codes(table))
    }
}

struct Bits<'a> {
    d: &'a [u8],
    at: usize,
    hold: u64,
    has: u32,
}

impl Bits<'_> {
    fn fill(&mut self) {
        while self.has <= 48 {
            let b = match self.d.get(self.at) {
                Some(0xFF) => match self.d.get(self.at + 1) {
                    Some(0) => {
                        self.at += 2;
                        0xFF
                    }
                    // A marker: the image ended, and the rest is zeros.
                    _ => 0,
                },
                Some(b) => {
                    self.at += 1;
                    *b
                }
                None => 0,
            };
            self.hold = self.hold << 8 | b as u64;
            self.has += 8;
        }
    }
    fn symbol(&mut self, c: &Codes) -> Option<u8> {
        self.fill();
        let (length, symbol) = c.0[(self.hold >> (self.has - 16) & 0xFFFF) as usize];
        self.has -= length as u32;
        (length > 0).then_some(symbol)
    }
    fn number(&mut self, bits: u8) -> i32 {
        if bits == 0 {
            return 0;
        }
        self.fill();
        self.has -= bits as u32;
        let v = (self.hold >> self.has & ((1 << bits) - 1)) as i32;
        if v < 1 << (bits - 1) { v - (1 << bits) + 1 } else { v }
    }
}

#[derive(Default)]
struct Part {
    h: usize,
    v: usize,
    quant: usize,
    dc: usize,
    ac: usize,
    before: i32,
    stride: usize,
    px: Vec<u8>,
}

/// The cosine of each frequency at each point, already with its weight.
fn cosines() -> [[f32; 8]; 8] {
    std::array::from_fn(|x| {
        std::array::from_fn(|u| {
            let weight = if u == 0 { 0.125f32.sqrt() } else { 0.5 };
            weight * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos()
        })
    })
}

fn block(f: &[f32; 64], cos: &[[f32; 8]; 8], out: &mut [u8], stride: usize) {
    let mut half = [0.0f32; 64];
    for v in 0..8 {
        let row = &f[v * 8..v * 8 + 8];
        if row.iter().all(|c| *c == 0.0) {
            continue;
        }
        for x in 0..8 {
            half[v * 8 + x] = (0..8).map(|u| row[u] * cos[x][u]).sum();
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let v: f32 = (0..8).map(|v| half[v * 8 + x] * cos[y][v]).sum();
            out[y * stride + x] = (v + 128.5).clamp(0.0, 255.0) as u8;
        }
    }
}

pub fn read(d: &[u8]) -> Option<Figure> {
    if d.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut quants = [[0f32; 64]; 4];
    let mut codes: [Option<Codes>; 8] = Default::default();
    let mut parts: Vec<(u8, Part)> = Vec::new();
    let (mut w, mut h, mut at) = (0, 0, 2);
    loop {
        let [0xFF, kind] = *d.get(at..at + 2)? else { return None };
        let size = u16::from_be_bytes([*d.get(at + 2)?, *d.get(at + 3)?]) as usize;
        let mut s = d.get(at + 4..at + 2 + size)?;
        at += 2 + size;
        match kind {
            0xDB => {
                while !s.is_empty() {
                    let q = quants.get_mut(s[0] as usize)?;
                    for (i, v) in s.get(1..65)?.iter().enumerate() {
                        q[ZIGZAG[i]] = *v as f32;
                    }
                    s = &s[65..];
                }
            }
            0xC4 => {
                while !s.is_empty() {
                    let (class, id) = (s[0] as usize >> 4, s[0] as usize & 15);
                    let counts = s.get(1..17)?;
                    let n: usize = counts.iter().map(|c| *c as usize).sum();
                    *codes.get_mut(class * 4 + id)? = Some(Codes::new(counts, s.get(17..17 + n)?)?);
                    s = &s[17 + n..];
                }
            }
            0xC0 => {
                h = u16::from_be_bytes([*s.get(1)?, *s.get(2)?]) as usize;
                w = u16::from_be_bytes([*s.get(3)?, *s.get(4)?]) as usize;
                if s[0] != 8 || s.get(5) != Some(&3) || w == 0 || h == 0 || w * h > 1 << 23 {
                    return None;
                }
                for c in s.get(6..15)?.chunks(3) {
                    parts.push((c[0], Part { h: c[1] as usize >> 4, v: c[1] as usize & 15, quant: c[2] as usize & 3, ..Default::default() }));
                }
            }
            0xDA => {
                for c in s.get(1..7)?.chunks(2) {
                    let p = &mut parts.iter_mut().find(|p| p.0 == c[0])?.1;
                    (p.dc, p.ac) = (c[1] as usize >> 4 & 3, c[1] as usize & 3);
                }
                break;
            }
            // Progressive and the others.
            0xC1..=0xCF => return None,
            _ => {}
        }
    }
    let (hm, vm) = (parts.iter().map(|p| p.1.h).max()?, parts.iter().map(|p| p.1.v).max()?);
    if parts.iter().any(|(_, p)| !(1..=2).contains(&p.h) || !(1..=2).contains(&p.v)) {
        return None;
    }
    let (across, down) = (w.div_ceil(8 * hm), h.div_ceil(8 * vm));
    for (_, p) in &mut parts {
        p.stride = across * p.h * 8;
        p.px = vec![0; p.stride * down * p.v * 8];
    }
    let (cos, mut bits) = (cosines(), Bits { d: &d[at..], at: 0, hold: 0, has: 0 });
    for my in 0..down {
        for mx in 0..across {
            for (_, p) in &mut parts {
                for i in 0..p.h * p.v {
                    let (dc, ac) = (codes[p.dc].as_ref()?, codes[4 + p.ac].as_ref()?);
                    let q = &quants[p.quant];
                    let mut f = [0.0f32; 64];
                    let n = bits.symbol(dc)?;
                    p.before += bits.number(n.min(15));
                    f[0] = p.before as f32 * q[0];
                    let mut k = 1;
                    while k < 64 {
                        let rs = bits.symbol(ac)?;
                        let (run, n) = (rs as usize >> 4, rs & 15);
                        if n == 0 {
                            if run < 15 {
                                break;
                            }
                            k += 16;
                            continue;
                        }
                        k += run;
                        let z = *ZIGZAG.get(k)?;
                        f[z] = bits.number(n) as f32 * q[z];
                        k += 1;
                    }
                    let (bx, by) = ((mx * p.h + i % p.h) * 8, (my * p.v + i / p.h) * 8);
                    let from = by * p.stride + bx;
                    block(&f, &cos, &mut p.px[from..], p.stride);
                }
            }
        }
    }
    let mut px = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let at = |i: usize| {
                let p = &parts[i].1;
                p.px[y * p.v / vm * p.stride + x * p.h / hm] as f32
            };
            let (l, b, r) = (at(0), at(1) - 128.0, at(2) - 128.0);
            let c = |v: f32| (v + 0.5).clamp(0.0, 255.0) as u8;
            px.extend([c(l + 1.402 * r), c(l - 0.344_14 * b - 0.714_14 * r), c(l + 1.772 * b), 255]);
        }
    }
    Some(Figure { w, h, px })
}
