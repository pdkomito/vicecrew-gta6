//! The three photos of each place, taken in the game: ferramentas/fotos.py packs them.

use crate::canvas::Figure;
use crate::jpeg;
use crate::places::PLACES;

pub const EACH: usize = 3;
/// Every photo has the size of its frame on a 1920 x 1080 screen: shown pixel by pixel, nothing is stretched.
pub const SIZE: (usize, usize) = (1328, 592);
static PACK: &[u8] = include_bytes!("../assets/photos.bin");

/// The pack starts with the size of each photo.
fn bytes(place: usize, angle: usize) -> Option<&'static [u8]> {
    let size = |i: usize| PACK.get(i * 4..i * 4 + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let which = place * EACH + angle;
    let mut at = PLACES.len() * EACH * 4;
    for i in 0..which {
        at += size(i)?;
    }
    PACK.get(at..at + size(which)?)
}

pub fn photo(place: u8, angle: u8) -> Option<Figure> {
    jpeg::read(bytes(place as usize, angle as usize % EACH)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_photo_opens_in_the_right_shape() {
        std::thread::scope(|s| {
            for part in 0..4 {
                s.spawn(move || {
                    for i in (0..PLACES.len()).filter(|i| i % 4 == part) {
                        for a in 0..EACH {
                            let f = photo(i as u8, a as u8).unwrap_or_else(|| panic!("photo {i}, {a}"));
                            assert_eq!((f.w, f.h), SIZE, "photo {i}, {a}");
                            let (low, high) = f.px.chunks(4).fold((255, 0), |(l, h), c| (c[1].min(l), c[1].max(h)));
                            assert!(high - low > 100, "photo {i}, {a} is flat");
                        }
                    }
                });
            }
        });
        assert_eq!(bytes(40, 0), None);
    }

    /// The same photo opened by another program: ferramentas/fotos.py writes a small one of each.
    #[test]
    fn the_colors_are_the_ones_of_another_reader() {
        let (f, checks) = (photo(6, 0).unwrap(), include_bytes!("../assets/photo_check.bin"));
        // The averages of 16 x 8 blocks.
        let (w, h) = (SIZE.0 / 16, SIZE.1 / 8);
        assert_eq!(checks.len(), 16 * 8 * 3);
        for (i, wanted) in checks.chunks(3).enumerate() {
            let (bx, by) = (i % 16 * w, i / 16 * h);
            for c in 0..3 {
                let sum: u32 = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| f.px[((by + y) * f.w + bx + x) * 4 + c] as u32).sum();
                let average = sum as f32 / (w * h) as f32;
                assert!((average - wanted[c] as f32).abs() < 2.5, "block {i}: {average} and {}", wanted[c]);
            }
        }
        assert!(jpeg::read(b"\xFF\xD8rubbish").is_none() && jpeg::read(&[]).is_none());
        let whole = bytes(6, 0).unwrap();
        assert!(jpeg::read(&whole[..300]).is_none());
    }
}
