//! Writes down the words the game makes while the map is open, to learn how the card of a place is filled. This file is not
//! in the mod that goes out.

use std::ffi::c_void;
use std::io::Write;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};

const EACH: usize = 9;
const MANY: usize = 16_384;
static COUNT: AtomicUsize = AtomicUsize::new(0);
static RING: [[AtomicU64; EACH]; MANY] = [const { [const { AtomicU64::new(0) }; EACH] }; MANY];

extern "C" {
    fn GetCurrentThreadId() -> u32;
}

static TOLD: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// How many fields of the screen changed, and what the mod took of them.
pub fn told(since: std::time::Instant) {
    TOLD[0].fetch_add(1, Relaxed);
    TOLD[1].fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
}
pub fn told_so_far() -> [u64; 2] {
    [TOLD[0].swap(0, Relaxed), TOLD[1].swap(0, Relaxed) / 1000]
}

/// Called for each text the game makes, by who is already in the way of them.
pub fn heard(marks: u32, key: u32, raw: *const u8, one: *mut c_void, two: *mut c_void) {
    let Some(line) = RING.get(COUNT.fetch_add(1, Relaxed)) else { return };
    line[1].store(key as u64 | (marks as u64) << 32, Relaxed);
    line[2].store((!one.is_null()) as u64 | ((!two.is_null()) as u64) << 1, Relaxed);
    if !raw.is_null() {
        let mut text = [0u8; 48];
        for (i, t) in text.iter_mut().enumerate() {
            *t = unsafe { *raw.add(i) };
            if *t == 0 {
                break;
            }
        }
        (0..6).for_each(|i| line[3 + i].store(u64::from_le_bytes(text[i * 8..][..8].try_into().unwrap()), Relaxed));
    }
    line[0].store(1 | (unsafe { GetCurrentThreadId() } as u64) << 32, Release);
}

pub fn restart() {
    COUNT.store(0, Relaxed);
    RING.iter().for_each(|l| l.iter().for_each(|n| n.store(0, Relaxed)));
}

/// Leaves what was heard in a file of the temporary folder: how many there were.
pub fn write() -> usize {
    let path = std::env::temp_dir().join("vicecrew_words.txt");
    let many = COUNT.load(Relaxed);
    let Ok(mut f) = std::fs::File::create(path) else { return 0 };
    for l in RING.iter().take(many) {
        let n: Vec<u64> = l.iter().map(|n| n.load(Relaxed)).collect();
        let text: Vec<u8> = n[3..].iter().flat_map(|n| n.to_le_bytes()).take_while(|b| *b != 0).collect();
        let _ = writeln!(f, "{:08X} {:08X} t{} a{} {}", n[1] as u32, (n[1] >> 32) as u32, n[0] >> 32, n[2], String::from_utf8_lossy(&text));
    }
    many
}
