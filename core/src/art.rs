//! The art of the screens (letters, figures and keys). What ships inside the mod is free: see licenses/;
//! anyone who wants other art puts the files in the `vicecrew` folder next to the mod, and they are used instead.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Says where to look, before the first screen, and returns what was found there.
pub fn look_in(folder: &Path) -> Vec<&'static str> {
    let _ = FOLDER.set(folder.to_path_buf());
    ["letters", "figures", "keys"].into_iter().filter(|n| from_outside(n).is_some()).collect()
}

/// The last eight bytes are the checksum of the rest: a cut or swapped file is refused.
fn verify(mut d: Vec<u8>) -> Option<Vec<u8>> {
    let end = d.len().checked_sub(8)?;
    let checksum = d[..end].iter().fold(0xCBF2_9CE4_8422_2325_u64, |s, b| (s ^ *b as u64).wrapping_mul(0x100_0000_01B3));
    let valid = d[end..] == checksum.to_le_bytes();
    d.truncate(end);
    valid.then_some(d)
}

pub fn from_outside(name: &str) -> Option<Vec<u8>> {
    // In the tests the screens are also measured with other art.
    let for_tests = if cfg!(debug_assertions) { std::env::var_os("VICECREW_ART").map(PathBuf::from) } else { None };
    let folder = for_tests.as_ref().or(FOLDER.get())?;
    verify(std::fs::read(folder.join(format!("{name}.bin"))).ok()?)
}

pub fn read_from(name: &str, inside: &'static [u8]) -> Cow<'static, [u8]> {
    from_outside(name).map_or(Cow::Borrowed(inside), Cow::Owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outside_file_is_only_taken_whole() {
        let checksum = |d: &[u8]| d.iter().fold(0xCBF2_9CE4_8422_2325_u64, |s, b| (s ^ *b as u64).wrapping_mul(0x100_0000_01B3)).to_le_bytes();
        let good = [&b"letters"[..], &checksum(b"letters")].concat();
        assert_eq!(verify(good.clone()).as_deref(), Some(&b"letters"[..]));
        assert_eq!(verify(good[..good.len() - 1].to_vec()), None);
        assert_eq!(verify([&b"letterx"[..], &checksum(b"letters")].concat()), None);
        assert_eq!((verify(vec![]), verify(vec![1, 2, 3])), (None, None));
    }
}
