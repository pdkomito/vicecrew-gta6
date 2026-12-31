//! The game's own icon of a place. While the place is of the gang, it is theirs: the crown, and the color of the gang on it and
//! on the ground around it, with the card the game has for it. The game picks the figure when it makes the icon, so the mod
//! has it made again with the crown in the place of the one of the gang of the story.
//!
//! The game keeps to itself what it did not show to the player yet: in those places its icon goes away, and the crown of the mod
//! stays alone. None of this goes in the save, so all of it is done again in a game that was just loaded.

use crate::bridge::Bridge;
use std::sync::LazyLock;
use vicecrew_core::atlas::{Pin, GROUNDS, PINS};
use vicecrew_core::data::{FACTIONS, LOCALS_SPRITE};
use vicecrew_core::places::PLACES;

/// Seconds between looks: the game brings icons back and puts its own colors on them again by itself.
const EACH: f64 = 1.0;
/// Seconds between looks while an icon is being made again.
const QUICK: f64 = 0.05;
/// Seconds until what was just put on an icon can be read back.
const SETTLES: f64 = 0.2;
/// Seconds to wait for one to go away and for it to come back, and how long the crown has to be there for the new one to
/// take it.
const GOES: f64 = 1.5;
const COMES: f64 = 4.0;
const TAKES: f64 = 0.6;
/// After this many times without the icon, the place has the crown of the mod.
const TRIES: u8 = 3;
/// Seconds between looks for the ones the game took off the map by itself, which happens inside some of the places.
const LATER: f64 = 2.0;
/// What the game answers for a place the player already knows, whose card has every line.
const KNOWN: i32 = 3;
/// Meters between where the icon of a place should be and where it is. The closest places are 80 m from each other.
const NEAR: f32 = 15.0;

/// Where the game keeps the icons of the map, from its start, and what says that one is of a ground.
const POOL: u64 = 0x7BC_6828;
const BY_GROUND: u64 = 0x7C_E900;
/// Bytes of an icon, where its figure is in them, and the most icons that make sense.
const ICON: usize = 0x150;
const FIGURE: usize = 0x100;
const MOST: usize = 0x4000;
/// The two styles of a hideout: the one with a ground and the one without.
const STYLES: [u32; 2] = [0x50A1_2A3A, 0xF41D_8A37];
/// What the game puts on the icon of a hideout that the player just emptied: the clock (`blip_overlay_clock`) with dull colors,
/// and a mark that always comes with it. A place of the gang is not closed for some days.
const CLOSED: [u32; 2] = [0x411A_3956, 0x5D1B_27CB];

/// Where the icon of each place is: in the middle of the ground, from one side to the other, or at the shop that hides it.
static SPOTS: LazyLock<[Option<[f32; 2]>; PLACES.len()]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let middle = |c: usize| {
            let along = GROUNDS[i].iter().map(|v| v[c]);
            (along.clone().fold(f32::MAX, f32::min) + along.fold(f32::MIN, f32::max)) / 2.0
        };
        match PINS[i] {
            Pin::Ground => Some([middle(0), middle(1)]),
            Pin::Front => Some([PLACES[i].pos[0], PLACES[i].pos[1]]),
            Pin::Nothing => None,
        }
    })
});

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// What the icons of the gang wear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dress {
    /// The colors, as a style of the map that goes over the one of the icon.
    pub style: u32,
    /// The crown.
    pub figure: u32,
}

/// The icon of a place, as it is in the memory of the game.
#[derive(Clone, Debug)]
struct Found {
    number: i32,
    wears: Vec<u32>,
    figure: u32,
}

/// The way to the icons. It only reads.
struct Pool<'a> {
    p: &'a Bridge,
    base: u64,
    start: u64,
    states: u64,
    capacity: usize,
    mask: u32,
}

impl<'a> Pool<'a> {
    fn open(p: &'a Bridge) -> Option<Self> {
        let base = p.game_base();
        let (mut at, mut b) = ([0; 8], [0; 0x38]);
        if base == 0 || !p.read(base + POOL, &mut at) || !p.read(u64::from_le_bytes(at), &mut b) {
            return None;
        }
        let it = Pool { p, base, start: u64_at(&b, 0), states: u64_at(&b, 0x28), capacity: u32_at(&b, 0x0C) as usize, mask: u32_at(&b, 0x30) };
        (u32_at(&b, 8) as usize == ICON && (1..=MOST).contains(&it.capacity) && it.mask != 0).then_some(it)
    }
    fn is_used(&self, state: u32) -> bool {
        state < 0x8000_0000 && state & self.mask == self.mask
    }
    /// The place this icon is of, with what it wears.
    fn read(&self, i: usize, state: u32) -> Option<(usize, Found)> {
        let (number, mut icon) = (((i as u32) << 8 | state >> 24) as i32, [0; ICON]);
        if !self.p.read(self.start + (i * ICON) as u64, &mut icon) {
            return None;
        }
        let icon = &icon;
        if icon[0x14A] != 0 || u32_at(icon, 0x140) as i32 != number || !STYLES.contains(&u32_at(icon, 0x88)) {
            return None;
        }
        let (mut spot, mut kind) = ([0; 0x38], [0; 8]);
        if !self.p.read(u64_at(icon, 0xB0), &mut spot) || !self.p.read(u64_at(&spot, 0) + 0x28, &mut kind) {
            return None;
        }
        let at = if u64_at(&kind, 0) == self.base + BY_GROUND { 0x30 } else { 0x10 };
        let [x, y] = [at, at + 4].map(|at| f32::from_bits(u32_at(&spot, at)));
        let place = SPOTS.iter().position(|s| s.is_some_and(|s| (s[0] - x).hypot(s[1] - y) < NEAR))?;
        let mut list = vec![0; u32_at(icon, 0x44).min(32) as usize * 4];
        let wears = if !list.is_empty() && self.p.read(u64_at(icon, 0x48), &mut list) { list.chunks(4).map(|c| u32_at(c, 0)).collect() } else { Vec::new() };
        Some((place, Found { number, wears, figure: u32_at(icon, FIGURE) }))
    }
    /// All of the places at once.
    fn all(&self) -> Option<[Option<Found>; PLACES.len()]> {
        let since = std::time::Instant::now();
        let mut states = vec![0; self.capacity * 4];
        if !self.p.read(self.states, &mut states) {
            return None;
        }
        let mut v = [const { None }; PLACES.len()];
        for (i, state) in states.chunks_exact(4).map(|s| u32_at(s, 0)).enumerate().filter(|(_, s)| self.is_used(*s)) {
            if let Some((place, f)) = self.read(i, state) {
                v[place] = Some(f);
            }
        }
        self.p.log_once(0x8C3, &format!("{} places found among the icons of the map in {:.2} ms", v.iter().flatten().count(), since.elapsed().as_secs_f64() * 1000.0));
        Some(v)
    }
    /// Only this one, if it is still the one of the place.
    fn one(&self, place: usize, number: i32) -> Option<Found> {
        let i = number as usize >> 8;
        let mut state = [0; 4];
        if i >= self.capacity || !self.p.read(self.states + i as u64 * 4, &mut state) {
            return None;
        }
        let state = u32::from_le_bytes(state);
        self.is_used(state).then(|| self.read(i, state)).flatten().filter(|(n, f)| *n == place && f.number == number).map(|(_, f)| f)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum Step {
    #[default]
    Rest,
    /// The icons of the batch are going away since this second.
    Leaving(f64),
    Coming(f64),
    /// All of them are back.
    Taking(f64),
}

pub struct Official {
    /// The number of the icon that has the crown, for each place.
    worn: [Option<i32>; PLACES.len()],
    /// The style they have, and the crown.
    style: u32,
    figure: u32,
    /// The places whose icon the mod took away.
    hidden: Vec<usize>,
    /// The places whose icon is or will be the game's.
    keeps: [bool; PLACES.len()],
    tries: [u8; PLACES.len()],
    /// The places whose icon the game took off the map, and when to look for them again.
    gone: [bool; PLACES.len()],
    gone_at: f64,
    step: Step,
    /// The places whose icon is being made again, and whether with the crown or as it was before the mod.
    batch: Vec<usize>,
    crowns: bool,
    /// The figures of the game that are giving way to the crown.
    swapped: Vec<u32>,
    /// Another save came in, and some of its icons may already have the crown.
    strays: bool,
    look_at: f64,
    /// Until then not even walking into a place makes the mod look at them.
    settled_at: f64,
    /// The place the player is in.
    inside: Option<usize>,
}

impl Default for Official {
    fn default() -> Self {
        Official {
            worn: [None; PLACES.len()], style: 0, figure: 0, hidden: Vec::new(), keeps: [false; PLACES.len()], tries: [0; PLACES.len()], gone: [false; PLACES.len()], gone_at: 0.0, step: Step::Rest,
            batch: Vec::new(),
            crowns: false, swapped: Vec::new(), strays: false, look_at: 0.0, settled_at: 0.0, inside: None,
        }
    }
}

/// The figure the game gives to the icon of a place: the one of who has it in the story.
fn figure_of(place: usize) -> u32 {
    FACTIONS.get(PLACES[place].owner as usize).map_or(LOCALS_SPRITE, |f| f.sprite)
}

impl Official {
    /// The place shows the icon of the game, with the crown: the mod does not put another.
    pub fn keeps(&self, place: usize) -> bool {
        self.keeps[place]
    }
    /// The icon of the game already has the crown.
    pub fn wears(&self, place: usize) -> bool {
        self.worn[place].is_some()
    }

    /// Takes from an icon what says that the place is closed, and puts the crown on it by hand if it has another figure: the
    /// game picks it again when it closes one, and not always the one of who has the place at the start of the story.
    fn reopen(p: &Bridge, f: &Found, d: Dress) {
        let closed: Vec<u32> = CLOSED.into_iter().filter(|c| f.wears.contains(c)).collect();
        if closed.is_empty() && f.figure == d.figure {
            return;
        }
        closed.iter().for_each(|c| p.icon_without(f.number, *c));
        p.icon_figure(f.number, d.figure);
        if closed.is_empty() {
            p.log_once(0x8C6, &format!("an icon of the gang had the figure {:08X}: the crown is on it by hand", f.figure));
        } else {
            p.log_once(0x8C2, "the clock of an emptied hideout is off the icons of the gang");
        }
    }

    /// Leaves exactly these places as the gang's. Without a dress, or where the game does not have its icon ready, the icon goes
    /// away. So does the one of the place the player is in: the map shows the rooms there, with the icon in the middle of them.
    pub fn sync(&mut self, p: &Bridge, now: f64, dress: Option<Dress>, inside: Option<usize>, ours: impl Fn(usize) -> bool) {
        if self.step != Step::Rest || now < self.settled_at || now < self.look_at && self.inside == inside {
            return;
        }
        self.inside = inside;
        self.look_at = now + EACH;
        let can: [bool; PLACES.len()] = std::array::from_fn(|i| {
            ours(i) && inside != Some(i) && dress.is_some() && PINS[i] != Pin::Nothing && self.tries[i] < TRIES && p.place_state(PLACES[i].id) == KNOWN
        });
        // The memory is only looked at when there is one of them.
        let pool = if self.strays || can.contains(&true) || self.worn.iter().any(Option::is_some) { Pool::open(p) } else { None };
        if let Some(all) = pool.as_ref().filter(|_| std::mem::take(&mut self.strays)).and_then(Pool::all) {
            self.worn = all.map(|f| f.filter(|f| f.wears.contains(&self.style)).map(|f| f.number));
        }
        if can.contains(&true) && pool.is_none() {
            p.log_once(0x8C0, "the icons of the map are not where this mod knows: the places of the gang only have its own");
        }
        let (mut back, mut wants) = (Vec::new(), Vec::new());
        for (i, place) in PLACES.iter().enumerate() {
            let mine = ours(i);
            self.keeps[i] = can[i] && pool.is_some();
            if self.keeps[i] {
                let (Some(d), Some(pool)) = (dress, &pool) else { continue };
                match self.worn[i].and_then(|n| pool.one(i, n)) {
                    Some(f) => {
                        if self.style != d.style && f.wears.contains(&self.style) {
                            p.icon_without(f.number, self.style);
                        }
                        if !f.wears.contains(&d.style) {
                            p.icon_with(f.number, d.style);
                            self.settled_at = now + SETTLES;
                        }
                        Self::reopen(p, &f, d);
                    }
                    None => {
                        self.worn[i] = None;
                        wants.push(i);
                    }
                }
                continue;
            }
            if self.worn[i].is_some() && !(mine && inside == Some(i)) {
                back.push(i);
                continue;
            }
            self.worn[i] = None;
            let hid = self.hidden.contains(&i);
            if !mine {
                self.tries[i] = 0;
                if hid {
                    p.hide_place(place.id, false);
                    self.hidden.retain(|n| *n != i);
                }
            } else if !p.place_is_hidden(place.id) {
                p.hide_place(place.id, true);
                let took = p.place_is_hidden(place.id);
                p.log_once(0x840 + i as u64, &format!("the game's own icon of {} goes away for the crown: {took}", place.name));
                if took && !hid {
                    self.hidden.push(i);
                }
            }
        }
        if let Some(pool) = pool.as_ref().filter(|_| !wants.is_empty() && (now >= self.gone_at || wants.iter().any(|i| !self.gone[*i]))) {
            let all = pool.all();
            // The ones the mod took away itself come back when it says so.
            wants.iter().for_each(|i| self.gone[*i] = all.as_ref().is_some_and(|all| all[*i].is_none()) && !self.hidden.contains(i));
            self.gone_at = now + LATER;
        }
        wants.retain(|i| !self.gone[*i]);
        (0..PLACES.len()).for_each(|i| self.keeps[i] &= !self.gone[i] || self.worn[i].is_some());
        if let Some(d) = dress {
            (self.style, self.figure) = (d.style, d.figure);
        }
        if !back.is_empty() {
            self.make_again(p, now, back, None);
        } else if !wants.is_empty() {
            self.make_again(p, now, wants, dress);
        }
    }

    fn make_again(&mut self, p: &Bridge, now: f64, batch: Vec<usize>, dress: Option<Dress>) {
        if let Some(d) = dress {
            for own in batch.iter().map(|i| figure_of(*i)) {
                if !self.swapped.contains(&own) && p.map_figure_for(own, d.figure) {
                    self.swapped.push(own);
                }
            }
        }
        for i in &batch {
            if let Some(n) = self.worn[*i].take() {
                p.icon_without(n, self.style);
            }
            p.hide_place(PLACES[*i].id, true);
        }
        self.hidden.retain(|n| !batch.contains(n));
        (self.batch, self.crowns, self.step, self.look_at) = (batch, dress.is_some(), Step::Leaving(now), now);
    }

    /// Every frame, takes care of the icons that are being made again.
    pub fn update(&mut self, p: &Bridge, now: f64) {
        if self.step == Step::Rest {
            self.swapped.drain(..).for_each(|own| _ = p.map_figure_for(own, 0));
            return;
        }
        if now < self.look_at {
            return;
        }
        self.look_at = now + QUICK;
        let found = Pool::open(p).and_then(|q| q.all());
        let is_there = |i: &usize| found.as_ref().is_some_and(|f| f[*i].is_some());
        match self.step {
            Step::Rest => {}
            Step::Leaving(since) => {
                if now - since < GOES && self.batch.iter().any(is_there) {
                    return;
                }
                self.batch.iter().for_each(|i| p.hide_place(PLACES[*i].id, false));
                self.step = Step::Coming(now);
            }
            Step::Coming(since) => {
                if now - since < COMES && !self.batch.iter().all(is_there) {
                    return;
                }
                p.log_once(0x8C1, &format!("{} icons of the game made again in {:.2} s", self.batch.iter().filter(|i| is_there(i)).count(), now - since));
                self.step = Step::Taking(now);
            }
            Step::Taking(since) if now - since < TAKES => {}
            Step::Taking(_) => {
                for i in std::mem::take(&mut self.batch) {
                    let icon = found.as_ref().and_then(|f| f[i].as_ref());
                    let number = icon.map(|f| f.number);
                    // One that did not go away in time still has the crown of before.
                    let has = icon.is_some_and(|f| f.wears.contains(&self.style));
                    if !self.crowns {
                        continue;
                    }
                    let took = has || number.is_some_and(|n| p.icon_with(n, self.style));
                    if let (true, Some(f)) = (took, icon) {
                        Self::reopen(p, f, Dress { style: self.style, figure: self.figure });
                    }
                    p.log_once(0x8D0 + i as u64, &format!("the game's own icon of {} has the crown and the color of the gang: {took}", PLACES[i].name));
                    if took {
                        (self.worn[i], self.tries[i]) = (number, 0);
                    } else {
                        self.tries[i] += 1;
                    }
                }
                // What was just put on them is only there to read some frames from now.
                (self.step, self.look_at, self.settled_at) = (Step::Rest, now + EACH, now + SETTLES);
            }
        }
    }

    /// The mod is leaving: the colors are the game's again. The figure is, the next time the game makes the icon.
    pub fn show_every(&mut self, p: &Bridge) {
        self.swapped.drain(..).for_each(|own| _ = p.map_figure_for(own, 0));
        for i in 0..PLACES.len() {
            let id = PLACES[i].id;
            if let Some(n) = self.worn[i].take() {
                p.icon_without(n, self.style);
            } else if self.hidden.contains(&i) || self.batch.contains(&i) {
                p.hide_place(id, false);
            }
        }
        *self = Self::default();
    }
    /// The game loaded another save some frames ago, and the icons with it. What the mod did in the meantime is on the new ones.
    pub fn forget(&mut self, p: &Bridge) {
        self.hidden.iter().chain(&self.batch).for_each(|i| p.hide_place(PLACES[*i].id, false));
        *self = Official { swapped: std::mem::take(&mut self.swapped), style: self.style, figure: self.figure, strays: self.style != 0, ..Self::default() };
    }
}
