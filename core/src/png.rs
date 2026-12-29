//! Writes a PNG image without compression, only to look at the screens outside the game.

pub fn png(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(h * (w * 4 + 1));
    for scanline in rgba.chunks(w * 4) {
        raw.push(0);
        raw.extend(scanline);
    }
    let mut z = vec![0x78, 0x01];
    let parts = raw.chunks(65_535).count();
    for (i, part) in raw.chunks(65_535).enumerate() {
        z.push((i + 1 == parts) as u8);
        z.extend((part.len() as u16).to_le_bytes());
        z.extend((!(part.len() as u16)).to_le_bytes());
        z.extend(part);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &raw {
        a = (a + *v as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend((b << 16 | a).to_be_bytes());
    let mut output = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = Vec::new();
    head.extend((w as u32).to_be_bytes());
    head.extend((h as u32).to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    for (name, data) in [(b"IHDR", &head), (b"IDAT", &z), (b"IEND", &Vec::new())] {
        output.extend((data.len() as u32).to_be_bytes());
        let mut block = name.to_vec();
        block.extend(data);
        let crc = !block.iter().fold(!0u32, |mut c, b| {
            c ^= *b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            c
        });
        output.extend(&block);
        output.extend(crc.to_be_bytes());
    }
    output
}
