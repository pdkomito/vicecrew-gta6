//! The card the game shows for one of its own hideouts on the map, with the words of the gang when the place is theirs. The
//! game makes each line from the key of a text, in one function: the mod answers there with another key, only while a card of
//! the gang is being filled. The figures, the lines and the place of everything stay the game's.

use crate::bridge::{joaat, Bridge};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use vicecrew_core::atlas::NAMES;
use vicecrew_core::card::{card, Safety};
use vicecrew_core::figures::map_icon;
use vicecrew_core::gang::Gang;
use vicecrew_core::lang::t;
use vicecrew_core::places::PLACES;

/// Seconds between looks at what changed in the gang.
const EACH: f64 = 0.5;
/// More texts than any card has: beyond them, what the game is filling is something else.
const LONGEST: u64 = 14;

/// The lines of a card that change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Line {
    Name,
    About,
    Money,
    Safety,
    Work,
    Has,
    /// With the name of the line in it, for the cards where the game has nothing beside it.
    HasAlone,
    WorkName,
    HasName,
}
const LINES: usize = 9;

/// The texts of the game in those lines.
fn line_of(key: u32) -> Option<Line> {
    Some(match key {
        // "Safe code: 1234".
        0x1377_6BA8 => Line::Money,
        // "All the valuables were found", in the place of the line of the valuables.
        0x3C11_3127 => Line::HasAlone,
        // High, medium, low, minimum twice, none and unknown.
        0x6FA2_E52A | 0x3E80_3701 | 0x548D_0BEC | 0xF94F_0003 | 0xFB2F_4AF7 | 0x717F_A2B8 | 0xBFBB_2FB5 => Line::Safety,
        // "$1,000 - $2,000", with none to three icons.
        0x22AF_5A57 | 0xF8ED_5872 | 0x0521_B57C | 0x833B_31B5 => Line::Work,
        0x5AE3_01AA | 0x75CE_1280 => Line::WorkName,
        // One to three icons.
        0xD939_6D3E | 0xCC66_D72A | 0x9EF2_B253 => Line::Has,
        0xFB6A_E6B1 => Line::HasName,
        _ => return None,
    })
}
/// "Security level", the only name of a line that stays, and what the game writes on the way to the line of the gains.
const KEPT: [u32; 4] = [0x11FD_5156, 0x40C4_73A8, 0x5D7A_D3CD, 0x22FF_9B8E];

/// The game's own words for how safe a place is, and for nothing.
fn safety_key(s: Safety) -> u32 {
    match s {
        Safety::Low => 0x548D_0BEC,
        Safety::Medium => 0x3E80_3701,
        Safety::High => 0x6FA2_E52A,
    }
}
const NONE: u32 = 0x717F_A2B8;

/// The card of the map, as the scripts have it (`UiTooltipCardDataProvider`): the number of its kind, and where the picture at
/// its top and its name are.
const CARD: u32 = 0x5993_81D5;
const PICTURE: u64 = 0x38;
const NAME: u64 = 0x50;
/// What the game asks for or warns about under the rest of the card: here, that who lived there was sent away for some days.
/// The key of the field of the card (`_requirementList`), the number of the kind of a list, and where a list has how many
/// things there are in it, followed by how many times it changed.
const ASKS: u32 = 0x702B_7C19;
const LIST: u32 = 0x847B_8FC4;
const COUNT: u64 = 0x10;
/// More things than any card has.
const MANY: u32 = 64;
/// Where the game has the fields of each kind of thing of the scripts, from its start, and where that points to.
const KINDS: [u64; 2] = [0x9E2_4DB0, 0x745_5FF0];
/// How many times the place of the list is looked for, and that it is not there.
const LOOKS: u32 = 5;

/// What the function of the game reads, from any of its threads.
pub struct Board {
    /// One bit for each place that shows the card of the gang.
    ours: AtomicU64,
    keys: [[AtomicU32; LINES]; PLACES.len()],
    /// The card being filled: the thread, how many texts it had and the place, or zero.
    card: AtomicU64,
    /// The crown for the top of the card, or zero, and the picture that was there.
    crown: AtomicU64,
    theirs: AtomicU64,
    /// The name of a place of the gang was just made, and the card on the screen is of one.
    named: AtomicBool,
    is_ours: AtomicBool,
    /// Where the game starts, or zero; where a card has the list of what it asks, or zero; and how many times that was looked for.
    base: AtomicU64,
    asks: AtomicU64,
    looks: AtomicU32,
    /// How many things were taken out of the list since the last name came, and how many in all.
    taken: AtomicU32,
    taken_in_all: AtomicU32,
}

/// Safe for any address.
fn u64_at(pos: u64) -> Option<u64> {
    let mut b = [0; 8];
    (pos > 0xFFFF && pos % 8 == 0 && (crate::window::ACTUAL.memory)(pos, &mut b)).then(|| u64::from_le_bytes(b))
}
fn is_a(kind: u32, pos: u64) -> bool {
    u64_at(pos).and_then(|kind| u64_at(kind + 0x18)).is_some_and(|n| n as u32 == kind)
}
fn is_card(pos: u64) -> bool {
    is_a(CARD, pos)
}
/// Goes through a table of the game: groups of 16 marks, with 0x80 in the empty ones, and of the 16 things they are of. The
/// answer is the first one with this number at its start.
fn in_table<const SIZE: usize>(groups: u32, start: u64, number: u32) -> Option<[u8; SIZE]> {
    let size = 16 + 16 * SIZE as u64;
    for group in (0..groups.min(4096) as u64).map(|i| start + i * size) {
        let mut marks = [0; 16];
        if !(crate::window::ACTUAL.memory)(group, &mut marks) {
            return None;
        }
        for i in (0..16).filter(|i| marks[*i as usize] < 0x80) {
            let mut thing = [0; SIZE];
            if (crate::window::ACTUAL.memory)(group + 16 + i * SIZE as u64, &mut thing) && thing[..4] == number.to_le_bytes() {
                return Some(thing);
            }
        }
    }
    None
}
/// Where the things of this kind have this field, from their start.
fn place_of(kinds: u64, kind: u32, field: u32) -> Option<u64> {
    let kind: [u8; 0x10] = in_table(u64_at(kinds + 0x10)? as u32, u64_at(kinds + 0x20)?, kind)?;
    let fields = u64::from_le_bytes(kind[8..].try_into().ok()?);
    let field: [u8; 0x20] = in_table(u64_at(fields)? as u32, u64_at(fields + 0x10)?, field)?;
    let at = u32::from_le_bytes(field[0x10..0x14].try_into().ok()?) as u64;
    // What every thing starts with is not counted.
    (at % 8 == 0 && at < 0x1000).then_some(at + 8)
}

impl Board {
    fn new() -> Self {
        Board { ours: AtomicU64::new(0), keys: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(0))), card: AtomicU64::new(0), crown: AtomicU64::new(0), theirs: AtomicU64::new(0), named: AtomicBool::new(false), is_ours: AtomicBool::new(false),
            base: AtomicU64::new(0), asks: AtomicU64::new(0), looks: AtomicU32::new(0), taken: AtomicU32::new(0), taken_in_all: AtomicU32::new(0) }
    }
    /// Where a card has the list of what it asks. The scripts only tell the game about it when they first make one.
    fn asks_at(&self) -> Option<u64> {
        let known = self.asks.load(Relaxed);
        if known != 0 {
            return Some(known);
        }
        let base = self.base.load(Relaxed);
        if base == 0 || self.looks.load(Relaxed) >= LOOKS {
            return None;
        }
        self.looks.fetch_add(1, Relaxed);
        let kinds = u64_at(base + KINDS[0]).filter(|k| *k == base + KINDS[1])?;
        let at = place_of(kinds, CARD, ASKS)?;
        self.asks.store(at, Relaxed);
        Some(at)
    }
    /// The list of a card of the gang is empty. The one of the others is as the game made it, even if it came before the name.
    /// The answer is its field, when it changed.
    fn tend_asks(&self, card: u64) -> Option<u64> {
        let field = card + self.asks_at()?;
        let list = u64_at(field).filter(|l| is_a(LIST, *l))?;
        let now = u64_at(list + COUNT)?;
        let (count, changes) = (now as u32, (now >> 32) as u32);
        let should = if self.is_ours.load(Relaxed) {
            if count == 0 || count > MANY {
                return None;
            }
            self.taken.store(count, Relaxed);
            self.taken_in_all.fetch_add(count, Relaxed);
            0
        } else {
            let taken = self.taken.swap(0, Relaxed);
            if taken == 0 || count != 0 {
                return None;
            }
            taken
        };
        // Only the two numbers of the list: what is in it stays where the scripts put it.
        unsafe { *((list + COUNT) as *mut u64) = (changes.wrapping_add(1) as u64) << 32 | should as u64 };
        Some(field)
    }
    /// A field of some screen changed. When it is of the card, the picture at the top is the crown while the name is of a place
    /// of the gang, whichever of the two comes first, and nothing is asked under it. The answer is the other fields that
    /// changed with it.
    fn changed(&self, field: u64) -> [Option<u64>; 2] {
        // Nothing is looked at until a card of the gang comes up.
        if !self.named.load(Relaxed) && !self.is_ours.load(Relaxed) {
            return [None; 2];
        }
        if is_card(field.wrapping_sub(PICTURE)) {
            self.paint(field);
        } else if is_card(field.wrapping_sub(NAME)) {
            let is_ours = self.named.swap(false, Relaxed);
            self.is_ours.store(is_ours, Relaxed);
            let (card, picture) = (field - NAME, field - NAME + PICTURE);
            let asks = self.tend_asks(card);
            if is_ours {
                self.taken.store(0, Relaxed);
            }
            return [self.paint(picture).then_some(picture), asks];
        } else if self.is_ours.load(Relaxed) && self.asks_at().is_some_and(|at| is_card(field.wrapping_sub(at))) {
            // The caller tells the game about this one.
            self.tend_asks(field - self.asks.load(Relaxed));
        }
        [None; 2]
    }
    fn paint(&self, picture: u64) -> bool {
        let (Some(now), crown) = (u64_at(picture), self.crown.load(Relaxed)) else { return false };
        if crown == 0 {
            return false;
        }
        if now != crown {
            self.theirs.store(now, Relaxed);
        }
        let should = if self.is_ours.load(Relaxed) { crown } else if now == crown { self.theirs.load(Relaxed) } else { now };
        if should != now {
            // It is the card, checked by who calls: a number of the script, and not one of its references.
            unsafe { *(picture as *mut u64) = should };
        }
        should != now
    }
    /// The key that takes the place of this one, if any. The game fills a card in one go, in one thread: the name, what the
    /// place is for, and the value of each line before the name of the line.
    pub fn answer(&self, thread: u32, key: u32) -> Option<u32> {
        let ours = self.ours.load(Acquire);
        if ours == 0 {
            return None;
        }
        let line = |place: usize, l: Line| Some(self.keys[place][l as usize].load(Relaxed)).filter(|k| *k != 0);
        let now = self.card.load(Relaxed);
        let is_filling = now != 0 && (now >> 32) as u32 == thread;
        if let Ok(i) = NAMES.binary_search_by_key(&key, |n| n.0) {
            let place = NAMES[i].1 as usize;
            if ours >> place & 1 == 1 {
                self.card.store((thread as u64) << 32 | 1 << 8 | place as u64, Relaxed);
                self.named.store(true, Relaxed);
                return line(place, Line::Name);
            }
            if is_filling {
                self.card.store(0, Relaxed);
            }
            self.named.store(false, Relaxed);
            return None;
        }
        if !is_filling {
            return None;
        }
        let (count, place) = (now >> 8 & 0xFF, (now & 0xFF) as usize);
        let which = match line_of(key) {
            None if count == 1 && !KEPT.contains(&key) => Some(Line::About),
            other => other,
        };
        let is_over = which == Some(Line::HasName) || count >= LONGEST;
        self.card.store(if is_over { 0 } else { now + (1 << 8) }, Relaxed);
        line(place, which?)
    }
}

static SHOWN: AtomicPtr<Board> = AtomicPtr::new(std::ptr::null_mut());
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_TOLD: AtomicUsize = AtomicUsize::new(0);

type Words = extern "C" fn(*mut u64, u32, u32, *const u8, *mut c_void, *mut c_void);
type Told = extern "C" fn(u64);

extern "C" {
    fn GetCurrentThreadId() -> u32;
}

/// In the place of the function of the game. It is called for every text on the screen: nothing here waits, writes to the log
/// or asks for memory.
extern "C" fn words(out: *mut u64, marks: u32, key: u32, raw: *const u8, one: *mut c_void, two: *mut c_void) {
    let go: Words = unsafe { std::mem::transmute(ORIGINAL.load(Acquire)) };
    #[cfg(feature = "rehearsal")]
    crate::probe::heard(marks, key, raw, one, two);
    // What was once here is never freed.
    let board = unsafe { SHOWN.load(Acquire).as_ref() };
    match board.and_then(|b| b.answer(unsafe { GetCurrentThreadId() }, key)) {
        // The second list has what goes in the holes of the text of the game: the gang's has none.
        Some(other) => go(out, marks, other, std::ptr::null(), one, std::ptr::null_mut()),
        None => go(out, marks, key, raw, one, two),
    }
}

/// In the place of what the scripts call after changing a field of the screen: the screen only reads it later.
extern "C" fn told(field: u64) {
    let go: Told = unsafe { std::mem::transmute(ORIGINAL_TOLD.load(Acquire)) };
    #[cfg(feature = "rehearsal")]
    let since = std::time::Instant::now();
    let also = unsafe { SHOWN.load(Acquire).as_ref() }.map_or([None; 2], |b| b.changed(field));
    #[cfg(feature = "rehearsal")]
    crate::probe::told(since);
    also.into_iter().flatten().for_each(|f| go(f));
    go(field)
}

/// The side of the mod: what each card says now.
pub struct Placards {
    /// The game asks the mod for the words.
    pub is_on: bool,
    pub board: &'static Board,
    said: HashMap<u32, String>,
    due: f64,
    /// The crown can go at the top of the cards, and was not given yet.
    takes_crown: bool,
}

impl Default for Placards {
    fn default() -> Self {
        // The game may be in the middle of a text when the mod leaves: this little is left behind.
        Placards { is_on: false, board: Box::leak(Box::new(Board::new())), said: HashMap::new(), due: 0.0, takes_crown: false }
    }
}

impl Placards {
    /// Puts the mod in the way of the texts of the game and of what changes on the screen. Only on the way in: with the game
    /// running it stops for 80 ms. VISE compares the start of each function with these bytes: in another version of the game
    /// the cards stay as they are.
    pub fn listen(&mut self, p: &Bridge) {
        SHOWN.store(self.board as *const Board as *mut Board, Release);
        self.board.base.store(p.game_base(), Relaxed);
        let start = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38];
        let texts = unsafe { p.hook(0x175_93E0, words as *const c_void, &ORIGINAL, &start) };
        self.is_on = texts == Some(0);
        let start = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCE];
        let fields = if self.is_on { unsafe { p.hook(0x151_7F10, told as *const c_void, &ORIGINAL_TOLD, &start) } } else { None };
        self.takes_crown = fields == Some(0);
        p.log_line(&format!("the cards of the map: words {texts:?}, picture {fields:?} (0 is right)"));
    }
    /// The crown at the top of the cards.
    fn give_crown(&mut self, p: &Bridge) {
        self.takes_crown = false;
        let image = map_icon();
        if let Some(made) = p.image("vicecrew_card_crown", image.w, image.h, &image.px) {
            p.log_line(&format!("the crown of the cards of the map is picture {:016X}", made.key_hash));
            self.board.crown.store(made.key_hash, Release);
        }
    }
    /// Puts the text under the key, if it is another one than before. Zero is not to touch the line.
    fn say(&mut self, p: &Bridge, name: &str, text: &str) -> u32 {
        let k = joaat(&format!("vicecrew_line_{name}"));
        if self.said.get(&k).is_none_or(|old| old != text) {
            if !p.override_text(k, text) {
                return 0;
            }
            self.said.insert(k, text.into());
        }
        k
    }
    /// `with_card` are the places of the gang whose icon is the one of the game.
    pub fn tend(&mut self, p: &Bridge, now: f64, g: Option<&Gang>, with_card: impl Fn(usize) -> bool) {
        if !self.is_on || now < self.due {
            return;
        }
        self.due = now + EACH;
        if self.board.taken_in_all.load(Relaxed) != 0 {
            p.log_once(0x8C5, &format!("the cards of the gang ask for nothing: their list is at {:X}, and had {} lines", self.board.asks.load(Relaxed), self.board.taken_in_all.load(Relaxed)));
        } else if self.board.looks.load(Relaxed) >= LOOKS && self.board.asks.load(Relaxed) == 0 {
            p.log_once(0x8C4, "the list of what a card asks was not found: it stays as the game has it");
        }
        let mut ours = 0u64;
        for i in (0..PLACES.len()).filter(|i| with_card(*i)) {
            let Some(g) = g else { break };
            let c = card(g, i as u8);
            let mut keys = [0; LINES];
            keys[Line::Name as usize] = self.say(p, "name", &c.name);
            keys[Line::About as usize] = self.say(p, &format!("about_{i}"), &c.about);
            keys[Line::Money as usize] = self.say(p, &format!("money_{i}"), &c.money);
            keys[Line::Safety as usize] = safety_key(c.safety);
            // There are few of these, and the places share them.
            keys[Line::Work as usize] = if c.work.is_empty() { NONE } else { self.say(p, &c.work, &c.work) };
            keys[Line::Has as usize] = if c.has.is_empty() { NONE } else { self.say(p, &c.has, &c.has) };
            let alone = format!("{}: {}", t("Has"), if c.has.is_empty() { t("Nothing here yet") } else { &c.has });
            keys[Line::HasAlone as usize] = self.say(p, &alone, &alone);
            keys[Line::WorkName as usize] = self.say(p, "work", t("Work"));
            keys[Line::HasName as usize] = self.say(p, "has", t("Has"));
            self.board.keys[i].iter().zip(keys).for_each(|(to, k)| to.store(k, Relaxed));
            ours |= 1 << i;
        }
        self.board.ours.store(ours, Release);
        if ours != 0 && self.takes_crown {
            self.give_crown(p);
        }
    }
    /// The mod is leaving: the cards are the game's again.
    pub fn close(&mut self, p: &Bridge) {
        self.board.ours.store(0, Release);
        self.board.crown.store(0, Release);
        self.said.drain().for_each(|(k, _)| p.restore_text(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys of a real card of the game, as they were heard: the one of Janjak's Garage.
    const HEARD: [u32; 11] = [0x941F_9CF4, 0xC7F4_610F, 0x6FA2_E52A, 0x11FD_5156, 0x40C4_73A8, 0xF8ED_5872, 0x5AE3_01AA, 0xD939_6D3E, 0xFB6A_E6B1, 0x57CA_A6B3, 0x208_5230D];
    const JANJAK: usize = 19;

    fn board() -> Board {
        let b = Board::new();
        for (i, k) in b.keys[JANJAK].iter().enumerate() {
            k.store(100 + i as u32, Relaxed);
        }
        b.ours.store(1 << JANJAK, Relaxed);
        b
    }
    fn of(l: Line) -> Option<u32> {
        Some(100 + l as u32)
    }

    #[test]
    fn the_card_of_the_gang_has_its_words_and_nothing_else_does() {
        assert_eq!(PLACES[JANJAK].name, "Janjak's Garage");
        let b = board();
        // Alone, no line of a card changes.
        assert!(HEARD[1..].iter().all(|k| b.answer(7, *k).is_none()));
        let said: Vec<_> = HEARD.iter().map(|k| b.answer(7, *k)).collect();
        use Line::*;
        assert_eq!(said, [of(Name), of(About), of(Safety), None, None, of(Work), of(WorkName), of(Has), of(HasName), None, None]);
        assert_eq!(b.card.load(Relaxed), 0, "over");
        // The card of another gang, right after.
        let theirs = HEARD.map(|k| if k == HEARD[0] { 0x9A96_55F2 } else { k });
        assert!(theirs.iter().all(|k| b.answer(7, *k).is_none()));
    }

    #[test]
    fn the_lines_the_game_only_has_sometimes_change_too() {
        use Line::*;
        let b = board();
        let ask = |keys: &[u32]| keys.iter().map(|k| b.answer(7, *k)).collect::<Vec<_>>();
        assert_eq!(ask(&[HEARD[0], 0x1234_5678, 0x1377_6BA8, 0x548D_0BEC]), [of(Name), of(About), of(Money), of(Safety)], "what it is for has a key nobody knew");
        assert_eq!(ask(&[HEARD[0], HEARD[1], 0x3C11_3127, 0x3E80_3701, 0x11FD_5156, 0x22AF_5A57, 0x5AE3_01AA]),
            [of(Name), of(About), of(HasAlone), of(Safety), None, of(Work), of(WorkName)]);
        // A card with nothing about the place.
        assert_eq!(ask(&[HEARD[0], 0x6FA2_E52A, 0x11FD_5156]), [of(Name), of(Safety), None]);
        assert_eq!(ask(&[HEARD[0], 0x11FD_5156]), [of(Name), None]);
    }

    /// A table of the game, with its things in the second group and what is left of another in the first.
    fn table<const SIZE: usize>(things: &[[u8; SIZE]]) -> Vec<u64> {
        let size = 16 + 16 * SIZE;
        let mut b = vec![0x80u8; 2 * size];
        b[16..16 + SIZE].copy_from_slice(&things[0]);
        for (i, x) in things.iter().enumerate() {
            b[size + 3 * i] = 7;
            let at = size + 16 + 3 * i * SIZE;
            b[at..at + SIZE].copy_from_slice(x);
        }
        b.chunks(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect()
    }
    fn a_field(key: u32, at: u32) -> [u8; 0x20] {
        let mut f = [0; 0x20];
        f[..4].copy_from_slice(&key.to_le_bytes());
        f[0x10..0x14].copy_from_slice(&at.to_le_bytes());
        f
    }

    #[test]
    fn the_place_of_a_field_comes_from_the_game() {
        let fields = table(&[a_field(0x1610_352B, 0x10), a_field(ASKS, 0x68), a_field(0x99, 0x13)]);
        let of_card = [2u64, 0, fields.as_ptr() as u64];
        let kind = |n: u32, at: u64| { let mut k = [0; 0x10]; k[..4].copy_from_slice(&n.to_le_bytes()); k[8..].copy_from_slice(&at.to_le_bytes()); k };
        let all = table(&[kind(5, 0), kind(CARD, of_card.as_ptr() as u64)]);
        let kinds = [0u64, 0, 2, 0, all.as_ptr() as u64];
        let at = |kind, field| place_of(kinds.as_ptr() as u64, kind, field);
        assert_eq!((at(CARD, ASKS), at(CARD, 0x99), at(CARD, 0x98), at(5, ASKS), at(6, ASKS)), (Some(0x70), None, None, None, None));
        assert_eq!(place_of(0x7FFF_0000_0010, CARD, ASKS), None);
    }

    /// The game warns under the card that who lived there was sent away. A place of the gang has nobody to come back.
    #[test]
    fn a_card_of_the_gang_asks_for_nothing_and_the_others_keep_what_they_ask() {
        const AT: usize = 14;
        let (kind, list_kind, other_kind) = ([0u64, 0, 0, CARD as u64], [0u64, 0, 0, LIST as u64], [0u64, 0, 0, 0x1234]);
        let mut list = [list_kind.as_ptr() as u64, 0x7777, 0, 0xEEEE];
        let mut card = [0u64; 40];
        (card[0], card[AT]) = (kind.as_ptr() as u64, list.as_ptr() as u64);
        let (card, list) = (card.as_mut_ptr(), list.as_mut_ptr());
        let read = |n: usize| unsafe { std::ptr::read_volatile(list.add(n)) };
        let put = |n: u32| unsafe { std::ptr::write_volatile(list.add(2), 40u64 << 32 | n as u64) };
        let field = |n: usize| unsafe { card.add(n) } as u64;
        let b = board();
        b.asks.store(AT as u64 * 8, Relaxed);
        for list_first in [false, true, true, false] {
            for (is_ours, n) in [(true, 1), (true, 2), (false, 1), (false, 3), (true, 1), (true, 0), (false, 0)] {
                let give = || { put(n); b.changed(field(AT)) };
                if list_first {
                    give();
                }
                b.answer(7, if is_ours { HEARD[0] } else { 0x9A96_55F2 });
                let also = b.changed(field(10));
                if !list_first {
                    assert_eq!(give(), [None; 2]);
                }
                assert_eq!(read(2) as u32, if is_ours { 0 } else { n }, "{list_first} {is_ours} {n}: {also:?}");
                assert!(read(0) == list_kind.as_ptr() as u64 && read(1) == 0x7777 && read(3) == 0xEEEE);
            }
        }
        // Something else where the list should be, or a number no list has.
        b.answer(7, HEARD[0]);
        b.changed(field(10));
        for (k, n) in [(other_kind.as_ptr() as u64, 1), (list_kind.as_ptr() as u64, 5000)] {
            unsafe { std::ptr::write_volatile(list, k) };
            put(n);
            b.changed(field(AT));
            assert_eq!(read(2) as u32, n);
        }
        // Where the list is was never found.
        unsafe { std::ptr::write_volatile(list, list_kind.as_ptr() as u64) };
        b.asks.store(0, Relaxed);
        put(1);
        (0..9).for_each(|_| _ = b.changed(field(AT)));
        assert_eq!(read(2) as u32, 1);
    }

    #[test]
    fn each_thread_of_the_game_fills_its_own_card() {
        let b = board();
        assert_eq!(b.answer(7, HEARD[0]), of(Line::Name));
        assert!(b.answer(8, HEARD[1]).is_none(), "another thread is not filling this card");
        assert!(b.answer(8, 0x9A96_55F2).is_none(), "nor ends it");
        assert_eq!(b.answer(7, HEARD[1]), of(Line::About));
        // What never ended does not go on forever.
        assert!((0..LONGEST).all(|_| b.answer(7, 1).is_none()) && b.answer(7, 0x6FA2_E52A).is_none());
        // Nothing of the gang: nothing to do.
        b.ours.store(0, Relaxed);
        assert!(HEARD.iter().all(|k| b.answer(7, *k).is_none()));
    }
}
