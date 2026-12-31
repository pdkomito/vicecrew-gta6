//! A place of the gang is only of the gang: whoever the game had living there goes away with everything they had, and does
//! not come back while the place is theirs. The walls, the doors, the lights and what the gang puts there are what is left.
//! If the place is lost, and during the missions of the story, the game has it all back.

use crate::bridge::{Bridge, Id, V3};
use crate::cast::Cast;
use crate::crew::Player;
use crate::heist::{POLICE, SECURITY};
use crate::prompts::distance;
use crate::war::{from_edge, GUARDS};
use crate::world::Kind;
use vicecrew_core::clutter::CLUTTER;
use vicecrew_core::data::OURS;
use vicecrew_core::gang::Gang;
use vicecrew_core::places::PLACES;
use vicecrew_core::turf::{self, AROUND};

/// Meters from the ground of a place at which it is looked after: farther than the game has anyone there.
const NEAR: f32 = 150.0;
const EVERY: f64 = 0.5;
/// Meters under and over where the game's own guards stand that are still of the place, and not of who lives upstairs.
const UNDER: f32 = 6.0;
const OVER: f32 = 8.0;
/// Meters each search covers, because the game gives a limited number of people at a time.
const SEARCH: f32 = 55.0;
/// Whoever is this far, or behind a wall, is not seen leaving.
const UNSEEN: f32 = 60.0;
/// Whoever is seen walks out, away from the middle of the place, for at most this many seconds. Told to go farther than this
/// many meters they would take the first vehicle they see.
const WALKS_TO: f32 = 22.0;
const WALKS: f64 = 14.0;
const PACE: f32 = 2.0;
/// The fallen stay for the player to search them, until they are this far.
const FALLEN: f32 = 30.0;

/// How many kinds of things are taken out in each frame, and how many come back: each one takes the game some 0.7 ms to go and
/// 0.03 to come back.
const OUT: usize = 3;
const BACK: usize = 24;
/// Something of the game that shows up again is looked for this often, this close to the player, and is asked for at most
/// this many times.
const LOOKS: f64 = 3.0;
const LOOK: f32 = 14.0;
const TRIES: u8 = 3;

struct Leaving {
    h: Id,
    since: f64,
}

/// An interior whose things were taken out.
struct Emptied {
    /// Which one it is, in the list of all of them.
    room: usize,
    /// The number the game gives to the interior this time.
    interior: i32,
    /// The next kind of thing to take out.
    next: usize,
    /// The sets of things that were on.
    sets: Vec<u32>,
    /// The kinds that showed up again, and how many times.
    back: Vec<(usize, u8)>,
}

#[derive(Default)]
pub struct Bare {
    due: f64,
    emptied: Vec<Emptied>,
    leaving: Vec<Leaving>,
    /// What goes back to the game a little at a time: the interior, and the next of its kinds of things.
    returning: Vec<(usize, usize)>,
    /// The sets still to be turned on, in interiors the game had already put away when they stopped being of the gang.
    owed: Vec<(usize, Vec<u32>)>,
    settle_at: f64,
    look_at: f64,
    /// How many left each place since the game was loaded, for the log.
    gone: Option<(u8, u32)>,
}

impl Bare {
    /// Everything goes back to how the game has it.
    pub fn leave(&mut self, p: &Bridge) {
        self.returning.extend(self.emptied.iter().map(|e| (e.room, 0)));
        for (room, next) in self.returning.drain(..) {
            CLUTTER[room].pieces[next..].iter().for_each(|x| p.hide_things(x.0, x.1, x.2, false));
        }
        self.owed.extend(self.emptied.iter().filter_map(|e| turn_back_on(p, e)));
        *self = Bare { owed: std::mem::take(&mut self.owed), ..Default::default() };
    }

    /// What could not go back goes back as soon as the game has the place there again.
    pub fn settle_debts(&mut self, p: &Bridge, now: f64, is_ours: impl Fn(u8) -> bool) {
        if self.owed.is_empty() || now < self.settle_at {
            return;
        }
        self.settle_at = now + EVERY;
        self.owed.retain(|(room, sets)| {
            let interior = p.interior_at(CLUTTER[*room].at);
            let is_there = !is_ours(CLUTTER[*room].place) && p.is_interior_ready(interior);
            if is_there {
                sets.iter().for_each(|s| p.turn_set(interior, *s, true));
            }
            !is_there
        });
    }

    /// The place of the gang the player is at, or about to be.
    fn place_near(g: &Gang, pos: V3) -> Option<u8> {
        (0..PLACES.len() as u8).filter(|i| g.owners[*i as usize] == OURS).map(|i| (i, from_edge(i, pos))).filter(|x| x.1 < NEAR).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }

    pub fn tend(&mut self, p: &Bridge, now: f64, g: &Gang, cast: &Cast, player: &Player) {
        self.move_things(p);
        if now < self.due {
            return;
        }
        self.due = now + EVERY;
        self.emptied.retain(|e| {
            let place = CLUTTER[e.room].place as usize;
            let ours = g.owners[place] == OURS;
            if !ours {
                self.returning.push((e.room, 0));
                self.owed.extend(turn_back_on(p, e));
                p.log_line(&format!("{} is not of the gang anymore: the game has its things back", PLACES[place].name));
            }
            ours
        });
        self.settle_debts(p, now, |i| g.owners[i as usize] == OURS);
        let Some(place) = Self::place_near(g, player.pos) else {
            self.leaving.clear();
            return;
        };
        self.look_after_things(p, now, place, player);
        self.see_people_off(p, now, place, cast, player);
    }

    /// Asks for the things of the place to go, once each of its interiors is there, and again every time the game loads it.
    fn look_after_things(&mut self, p: &Bridge, now: f64, place: u8, player: &Player) {
        for (room, clutter) in CLUTTER.iter().enumerate().filter(|(_, c)| c.place == place && !(c.pieces.is_empty() && c.sets.is_empty())) {
            let interior = p.interior_at(clutter.at);
            if !p.is_interior_ready(interior) {
                continue;
            }
            let e = match self.emptied.iter().position(|e| e.room == room) {
                Some(i) => &mut self.emptied[i],
                None => {
                    // The ones that are off because of the gang, and not of the game.
                    let sets = self.owed.iter().position(|x| x.0 == room).map_or(Vec::new(), |i| self.owed.remove(i).1);
                    self.emptied.push(Emptied { room, interior: 0, next: 0, sets, back: Vec::new() });
                    self.emptied.last_mut().unwrap()
                }
            };
            if e.interior == interior {
                continue;
            }
            (e.interior, e.next) = (interior, 0);
            self.look_at = now + LOOKS;
            e.back.clear();
            for set in clutter.sets.iter().copied().filter(|s| p.is_set_on(interior, *s)) {
                p.turn_set(interior, set, false);
                if !e.sets.contains(&set) {
                    e.sets.push(set);
                }
            }
            p.log_line(&format!("{}: {} kinds of things of the game and {} sets out of its interior {interior}", PLACES[place as usize].name, clutter.pieces.len(), e.sets.len()));
        }
        let is_done = |e: &Emptied| e.next == CLUTTER[e.room].pieces.len();
        if now >= self.look_at && self.emptied.iter().any(|e| CLUTTER[e.room].place == place) && self.emptied.iter().all(is_done) {
            self.look_at = now + LOOKS;
            self.look_for_what_is_back(p, place, player.pos);
        }
    }
    /// What the game put again next to the player, on its own.
    fn look_for_what_is_back(&mut self, p: &Bridge, place: u8, pos: V3) {
        for h in p.everything(Kind::Thing, pos, LOOK) {
            let model = p.model_of(h);
            let of_it = |e: &&mut Emptied| CLUTTER[e.room].place == place && CLUTTER[e.room].pieces.binary_search_by_key(&model, |x| x.0).is_ok();
            let mut rooms = self.emptied.iter_mut().filter(of_it).peekable();
            let Some(at) = rooms.peek().and_then(|_| p.pos(h)) else { continue };
            for e in rooms {
                let pieces = CLUTTER[e.room].pieces;
                let first = pieces.partition_point(|x| x.0 < model);
                let Some(i) = (first..pieces.len()).take_while(|i| pieces[*i].0 == model).find(|i| distance(pieces[*i].1, at) <= pieces[*i].2) else { continue };
                if p.is_of_script(h) || !p.is_visible(h) {
                    break;
                }
                let tries = match e.back.iter_mut().find(|x| x.0 == i) {
                    Some(x) => &mut x.1,
                    None => {
                        e.back.push((i, 0));
                        &mut e.back.last_mut().unwrap().1
                    }
                };
                if *tries < TRIES {
                    *tries += 1;
                    take_out(p, pieces[i]);
                    p.log_once(0x7A00_0000 | (e.room as u64) << 16 | i as u64, &format!("{}: {model:016X} showed up again", PLACES[place as usize].name));
                }
                break;
            }
        }
    }

    /// One interior at a time, and first what goes back.
    fn move_things(&mut self, p: &Bridge) {
        if let Some((room, next)) = self.returning.last_mut() {
            let pieces = CLUTTER[*room].pieces;
            let until = (*next + BACK).min(pieces.len());
            pieces[*next..until].iter().for_each(|x| p.hide_things(x.0, x.1, x.2, false));
            *next = until;
            if until == pieces.len() {
                self.returning.pop();
            }
        } else if let Some(e) = self.emptied.iter_mut().find(|e| e.next < CLUTTER[e.room].pieces.len()) {
            let pieces = CLUTTER[e.room].pieces;
            let until = (e.next + OUT).min(pieces.len());
            pieces[e.next..until].iter().for_each(|x| take_out(p, *x));
            e.next = until;
        }
    }

    fn see_people_off(&mut self, p: &Bridge, now: f64, place: u8, cast: &Cast, player: &Player) {
        let side = p.side_of(player.h);
        let mut out = 0;
        // Whoever is on the way out is not in the group of the guards anymore: they are followed by who they are.
        self.leaving.retain(|x| {
            let Some(at) = Some(x.h).filter(|h| p.exists(*h) && !p.is_down(*h)).and_then(|h| p.pos(h)) else { return false };
            let goes = now - x.since > WALKS || is_unseen(p, x.h, at, player);
            if goes {
                p.take_out(x.h);
                out += 1;
            }
            !goes
        });
        for h in tenants(p, place, cast, player) {
            let Some(at) = p.pos(h).filter(|_| !self.leaving.iter().any(|x| x.h == h)) else { continue };
            let hidden = is_unseen(p, h, at, player);
            if p.is_down(h) {
                if hidden && distance(at, player.pos) > FALLEN {
                    p.take_out(h);
                }
            } else if hidden {
                p.take_out(h);
                out += 1;
            } else {
                // In front of the player nobody vanishes: they stop whatever they were doing, even a fight, and leave.
                if side != 0 {
                    p.take_side(h, side);
                }
                p.stay_calm(h);
                p.get_up(h);
                p.go_to(h, way_out(place, at), PACE);
                self.leaving.push(Leaving { h, since: now });
            }
        }
        if out > 0 {
            let before = self.gone.filter(|x| x.0 == place).map_or(0, |x| x.1);
            self.gone = Some((place, before + out));
            if before == 0 {
                p.log_line(&format!("{} is of the gang: {out} people of the game out of it", PLACES[place as usize].name));
            }
        }
    }
}

/// The game does nothing about a rule it already has, even with the things there again: it is always a new one.
fn take_out(p: &Bridge, (model, at, radius): (u64, V3, f32)) {
    p.hide_things(model, at, radius, false);
    p.hide_things(model, at, radius, true);
}

/// The sets that could not be turned on, because the game has put the place away.
fn turn_back_on(p: &Bridge, e: &Emptied) -> Option<(usize, Vec<u32>)> {
    if p.is_interior_ready(e.interior) {
        e.sets.iter().for_each(|s| p.turn_set(e.interior, *s, true));
        return None;
    }
    (!e.sets.is_empty()).then(|| (e.room, e.sets.clone()))
}

/// Straight away from the middle of the place.
fn way_out(place: u8, at: V3) -> V3 {
    let c = turf::of_place(place).center;
    let (x, y) = (at[0] - c[0], at[1] - c[1]);
    let far = x.hypot(y);
    let [x, y] = if far < 0.5 { [1.0, 0.0] } else { [x / far, y / far] };
    [at[0] + x * WALKS_TO, at[1] + y * WALKS_TO, at[2]]
}

/// The heights of the place, by where the game's own guards stand.
fn heights(place: u8) -> (f32, f32) {
    let floor = turf::of_place(place).center[2] + 1.0;
    let of_the_place = |q: &&[f32; 3]| turf::of_place(place).holds(**q);
    let (low, high) = PLACES[place as usize].posts.iter().filter(of_the_place).fold((floor, floor), |(l, h), q| (l.min(q[2]), h.max(q[2])));
    (low - UNDER, high + OVER)
}

/// Everyone the game itself has at the place. Whoever only passes by on the sidewalk is of the street, and the police comes
/// and goes as it wants.
fn tenants(p: &Bridge, place: u8, cast: &Cast, player: &Player) -> Vec<Id> {
    let a = turf::of_place(place);
    let (low, high) = heights(place);
    let mut all = p.everything(Kind::Person, a.center, a.radius.min(SEARCH) + AROUND);
    if a.radius > SEARCH {
        for h in p.everything(Kind::Person, player.pos, SEARCH) {
            if !all.contains(&h) {
                all.push(h);
            }
        }
    }
    all.retain(|h| {
        if *h == player.h || cast.is_ours(*h) || cast.is_expected(p, *h) {
            return false;
        }
        let Some(at) = p.pos(*h) else { return false };
        let edge = a.edge(at);
        if edge > 0.0 || !(low..high).contains(&at[2]) {
            return false;
        }
        let side = p.side_of(*h);
        if GUARDS.contains(&side) {
            return true;
        }
        // The partner of the story, the police, whoever a mission put there and whoever is driving through.
        if [POLICE, SECURITY].contains(&side) || p.is_of_script(*h) || p.is_with(*h, player.h) || p.in_vehicle(*h) {
            return false;
        }
        edge <= -AROUND || p.interior_of(*h) != 0
    });
    all
}

/// Behind something, out of the picture or too far to be noticed.
fn is_unseen(p: &Bridge, h: Id, at: V3, player: &Player) -> bool {
    const EYES: f32 = 0.7;
    let up = |q: V3| [q[0], q[1], q[2] + EYES];
    distance(at, player.pos) > UNSEEN || !p.in_view(at, 1.0) || p.is_blocked(up(player.pos), up(at), player.h) && p.is_blocked(up(player.pos), at, h)
}
