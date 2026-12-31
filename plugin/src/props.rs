//! The things of the headquarters in the world. The rules were learned the hard way: the game creates the object when
//! it wants and does not say which one it is; the handle of a deleted object crashes the game. So nothing is kept:
//! every use searches again, by model and place. To avoid mixing up two equal ones, there is no other of the same
//! model where a prop is about to be born, and none comes in until it appears; a request nobody wants anymore is
//! followed until it is born, and then the prop leaves.

use crate::furniture::FIRST_AID;
use crate::prompts::distance;
use crate::bridge::{mm3_64, Bridge, Id, V3};
use vicecrew_core::gang::Spot;
use std::collections::HashMap;

const NEAR: f32 = 0.12;
/// Nobody else this close: then what a search finds here is not a neighbor. The bags of weed are 16.5 cm apart.
const SNUG: f32 = 0.15;
const FREE: f32 = 0.45;
/// Two props of the same model farther apart than this are never mixed up: neither is within the radius in which the
/// other is searched for.
const FAR: f32 = 0.7;
/// Seconds until asking again for a prop that did not appear. In the game the first one took 1.0 s.
const WAIT: f64 = 30.0;
/// How many can be on their way at the same time.
const AT_ONCE: usize = 8;
/// How long to wait for the birth of a prop nobody wants anymore.
const GIVES_UP: f64 = 60.0;
/// The keypads have their origin on the floor and the body up here. The game puts the body, not the origin, where a
/// thing is asked for, and it is the body that a search has to reach, without the origin being too far below: measured
/// in the game, from this high both are the same distance away.
const HIGH: (&str, f32) = (crate::doors::KEYPAD, 1.188);
const SEEN_FROM: f32 = 0.87;
/// The game says which room a thing is in by its origin, and a keypad may have it under the floor. So it is born this
/// much higher, says its room, goes down, and is told that it is still there.
const LIFTED: f32 = 0.2;
/// How long until the game knows the room of what was just moved, and how many times that is tried.
const SETTLES: f64 = 0.3;
const TRIES: u32 = 6;
/// Seconds between two looks at a prop that is in its place.
const LOOKS: f64 = 3.0;
/// A thing that leaves its place with the player this close was taken by them, and the mod would give another one forever.
/// So many times, this far apart, and none of that model comes back until another save is loaded. The same for one the game
/// never shows: each one asked for may be lying around somewhere.
const HANDS: f32 = 4.0;
const APART: f64 = 5.0;
/// Seconds after which one that is gone was taken by the game, and not lost by the mod.
const SOON: f64 = 8.0;
const MOST: u32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    /// The piece of furniture and the number of the prop in it.
    pub key_hash: (usize, u8),
    pub model: &'static str,
    pub pos: V3,
    pub heading: f32,
    /// The interior it is in, 0 on the street, when that is known.
    pub interior: Option<i32>,
}

fn is_high(model: &str) -> bool {
    model == HIGH.0
}
/// The prop of this model with its origin here.
fn find(p: &Bridge, model: &str, pos: V3, radius: f32) -> Option<Id> {
    if !is_high(model) {
        return p.find_first(mm3_64(model), pos, radius);
    }
    let look = |x: f32, y: f32, more: f32| p.find_first(mm3_64(model), [x, y, pos[2] + SEEN_FROM], radius + SEEN_FROM / 2.0 + more).and_then(|h| Some((h, p.pos(h)?)));
    let (h, q) = look(pos[0], pos[1], 0.0)?;
    if distance(q, pos) < radius {
        return Some(h);
    }
    // The one on the other side of a thin wall is closer: this one is looked for from farther away from it.
    let away = [pos[0] - q[0], pos[1] - q[1]].map(|v| v * 2.0);
    look(pos[0] + away[0], pos[1] + away[1], away[0].hypot(away[1])).filter(|(_, q)| distance(*q, pos) < radius).map(|x| x.0)
}
fn create(p: &Bridge, model: &str, pos: V3) -> bool {
    let up = if is_high(model) { HIGH.1 } else { 0.0 };
    p.create(mm3_64(model), [pos[0], pos[1], pos[2] + up])
}

/// The box of first aid is only seen: what is in it is on the page of its piece, and the game had its own way to open it.
fn settle(p: &Bridge, model: &str, h: Id) {
    if model == FIRST_AID {
        p.empty_it(h);
    }
}

/// From the place of something to the map: x to its right, y to its back.
pub fn on_map(l: Spot, x: f32, y: f32, z: f32) -> V3 {
    let (s, c) = l.heading.sin_cos();
    [l.x + x * c - y * s, l.y + x * s + y * c, l.z + z]
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    New,
    Requested,
    Ready,
    Failed,
}

struct Placed {
    wanted: Prop,
    /// Where it really is, or where it was requested.
    placed_at: (V3, f32),
    phase: Phase,
    at: f64,
    times: u32,
    /// Where it was already checked that none was left from before: the creation goes in another frame.
    looked_at: Option<V3>,
    /// When it was last asked for, and how many times in a row it was gone right after.
    asked_at: f64,
    gone: u32,
    /// The room it said it is in, for the ones that can have the origin under the floor; 0 when it never said.
    room: Option<u32>,
}

impl Placed {
    /// Where it should be now.
    fn home(&self) -> V3 {
        let q = &self.wanted;
        let up = if is_high(q.model) && self.room.is_none() && q.interior.is_some_and(|i| i != 0) { LIFTED } else { 0.0 };
        [q.pos[0], q.pos[1], q.pos[2] + up]
    }
}

struct Removal {
    model: &'static str,
    pos: V3,
    /// It was requested from the game and has not appeared yet.
    spawns: bool,
    until: f64,
}

#[derive(Default)]
pub struct Props {
    placed: Vec<Placed>,
    erase: Vec<Removal>,
    turn: usize,
    /// After deletion, the object can still be found for a few frames: nothing is searched for until it is gone.
    rest_until: f64,
    proved: bool,
    /// Does the game have this model? Asked only once.
    exists: HashMap<u64, bool>,
    /// How many times one of this model was taken or never showed up, and the last one.
    lost: HashMap<&'static str, (u32, f64)>,
}

/// One more of this model is gone. True when there have been too many.
fn lose(p: &Bridge, lost: &mut HashMap<&'static str, (u32, f64)>, now: f64, model: &'static str, how: &str) -> bool {
    let (n, last) = lost.entry(model).or_insert((0, f64::MIN));
    // Several at once are one look away: the game took the room out, or put it back.
    if now - *last > APART {
        (*n, *last) = (*n + 1, now);
        p.log_line(&format!("{model} {how}: {n} of {MOST}{}", if *n == MOST { "; no more of these" } else { "" }));
    }
    *n >= MOST
}

impl Props {
    pub fn is_blank(&self) -> bool {
        self.placed.is_empty() && self.erase.is_empty()
    }
    pub fn ready(&self) -> usize {
        self.placed.iter().filter(|p| p.phase == Phase::Ready).count()
    }
    /// Is there one of this model right here?
    pub fn is_ready_at(&self, model: &str, pos: V3) -> bool {
        self.placed.iter().any(|x| x.phase == Phase::Ready && x.wanted.model == model && distance(x.placed_at.0, pos) < 0.05)
    }

    /// The props that must exist now. The extra ones leave; the same prop at another place is only moved.
    pub fn want(&mut self, now: f64, wanted: Vec<Prop>) {
        let erase = &mut self.erase;
        self.placed.retain(|p| {
            let stays = wanted.iter().any(|q| q.key_hash == p.wanted.key_hash && q.model == p.wanted.model);
            if !stays {
                match p.phase {
                    // The requested one may not have appeared yet.
                    Phase::Requested => erase.push(Removal { model: p.wanted.model, pos: p.placed_at.0, spawns: true, until: now + GIVES_UP }),
                    Phase::Ready => erase.push(Removal { model: p.wanted.model, pos: p.placed_at.0, spawns: false, until: now + 1.0 }),
                    _ => {}
                }
            }
            stays
        });
        for q in wanted {
            match self.placed.iter_mut().find(|p| p.wanted.key_hash == q.key_hash) {
                Some(p) => p.wanted = q,
                None => self.placed.push(Placed { placed_at: (q.pos, q.heading), wanted: q, phase: Phase::New, at: now, times: 0, looked_at: None, asked_at: f64::MIN, gone: 0, room: None }),
            }
        }
    }

    /// Another save: nothing from before is in the world, except what was on its way, which leaves when it shows up.
    pub fn forget(&mut self, now: f64) {
        self.erase.retain(|a| a.spawns);
        self.lost.clear();
        let coming = self.placed.drain(..).filter(|x| x.phase == Phase::Requested);
        self.erase.extend(coming.map(|x| Removal { model: x.wanted.model, pos: x.placed_at.0, spawns: true, until: now + GIVES_UP }));
    }

    /// The mod is leaving: what is in its place goes with it. Each one is searched for once, and no two are this close,
    /// so a deleted one is never found again.
    pub fn erase_all(&mut self, p: &Bridge) {
        for x in self.placed.iter().filter(|x| x.phase == Phase::Ready) {
            if let Some(h) = find(p, x.wanted.model, x.placed_at.0, NEAR) {
                p.erase(h);
            }
        }
        (self.placed, self.erase) = Default::default();
    }

    /// A prop of this model is about to be born or to leave from here: another equal one at the same place would be
    /// taken for it.
    fn is_waiting(&self, me: usize, model: &str, pos: V3) -> bool {
        self.placed.iter().enumerate().any(|(i, x)| i != me && x.phase == Phase::Requested && x.wanted.model == model && distance(x.placed_at.0, pos) < FAR)
            || self.erase.iter().any(|a| a.model == model && distance(a.pos, pos) < FAR)
    }

    /// Where to ask for the prop: at its place or, with another equal one nearby, above it.
    fn cradle(&self, me: usize) -> Option<V3> {
        let (q, home) = (&self.placed[me].wanted, self.placed[me].home());
        [0.0, 1.0, 2.0, 3.0, -1.0].map(|z| [home[0], home[1], home[2] + z]).into_iter().find(|b| {
            let elapsed_since = self.placed.iter().enumerate().any(|(i, x)| i != me && x.phase == Phase::Ready && x.wanted.model == q.model && distance(x.placed_at.0, *b) < FAR);
            !elapsed_since && !self.is_waiting(me, q.model, *b)
        })
    }

    /// A little per frame: one prop to remove and one to settle. A new prop takes three: see if the model exists, see
    /// if one was left from before, and ask. The very first one froze the game for 20 ms when it all went together.
    pub fn tend(&mut self, p: &Bridge, now: f64, me: Id, interior: i32, player: V3) {
        if now < self.rest_until {
            return;
        }
        if let Some(a) = self.erase.pop() {
            match find(p, a.model, a.pos, if a.spawns { FREE } else { NEAR }) {
                Some(h) => {
                    p.erase(h);
                    self.rest_until = now + 0.2;
                    return;
                }
                None if now < a.until => self.erase.insert(0, a),
                None => {}
            }
        }
        if self.placed.is_empty() {
            return;
        }
        let requested = self.placed.iter().filter(|p| p.phase == Phase::Requested).count();
        // Whoever has nothing to do now does not take the turn of the others: fifty props came in one by one in 20 s.
        let is_over = |x: &Placed| self.lost.get(x.wanted.model).is_some_and(|(n, _)| *n >= MOST);
        let busy = |x: &Placed| match x.phase {
            Phase::New => now >= x.at && requested < AT_ONCE && !is_over(x),
            Phase::Requested => true,
            Phase::Ready => now - x.at > LOOKS,
            Phase::Failed => now - x.at > 30.0,
        };
        let many = self.placed.len();
        self.turn = (1..=many).map(|i| (self.turn + i) % many).find(|i| busy(&self.placed[*i])).unwrap_or(self.turn % many);
        // A prop being moved goes first, if no equal one is about to be born where it will be.
        let moves = |i: usize| {
            let x = &self.placed[i];
            x.phase == Phase::Ready && x.placed_at != (x.home(), x.wanted.heading) && !self.is_waiting(i, x.wanted.model, x.wanted.pos)
        };
        let turn = (0..self.placed.len()).find(|i| moves(*i)).unwrap_or(self.turn);
        let (drift, fits) = (moves(turn), !self.is_waiting(turn, self.placed[turn].wanted.model, self.placed[turn].wanted.pos));
        let cradle = if self.placed[turn].phase == Phase::New { self.cradle(turn) } else { None };
        // None of the ones already in the world is where this one goes.
        let alone = fits && {
            let q = &self.placed[turn].wanted;
            !self.placed.iter().any(|x| x.phase == Phase::Ready && x.wanted.model == q.model && distance(x.placed_at.0, q.pos) < SNUG)
        };
        let x = &mut self.placed[turn];
        let model = mm3_64(x.wanted.model);
        match x.phase {
            Phase::New if self.lost.get(x.wanted.model).is_some_and(|(n, _)| *n >= MOST) => {}
            Phase::New if now >= x.at && requested < AT_ONCE => {
                match self.exists.get(&model) {
                    None => {
                        self.exists.insert(model, p.model_exists(model));
                        return;
                    }
                    Some(false) => {
                        p.log_once(model, &format!("prop the game does not have: {}", x.wanted.model));
                        self.exists.remove(&model);
                        x.phase = Phase::Failed;
                        x.at = now;
                        return;
                    }
                    Some(true) => {}
                }
                let Some(cradle) = cradle else {
                    x.at = now + 0.5;
                    return;
                };
                // One may have been left from before, exactly here: then it is only taken care of. Boxes of the same model are
                // piled up, so the neighbors are not good enough.
                if let Some(h) = find(p, x.wanted.model, x.wanted.pos, NEAR).filter(|_| x.looked_at.is_none() && alone) {
                    settle(p, x.wanted.model, h);
                    x.placed_at = (x.wanted.pos, x.wanted.heading);
                    (x.phase, x.at) = (Phase::Ready, now);
                    return;
                }
                // Or somewhere around, and it is the one that moves here.
                let looked_at = x.looked_at.take().is_some_and(|o| distance(o, cradle) < 0.3);
                let remained = !looked_at && find(p, x.wanted.model, cradle, FREE).is_some();
                if !looked_at && !remained {
                    x.looked_at = Some(cradle);
                    return;
                }
                x.times += 1;
                x.placed_at = (cradle, x.wanted.heading);
                if !remained && !create(p, x.wanted.model, cradle) {
                    x.at = now + 0.5;
                    if x.times > 20 {
                        p.log_line(&format!("prop refused by the game: {}", x.wanted.model));
                        x.phase = Phase::Failed;
                    }
                    return;
                }
                x.phase = Phase::Requested;
                (x.at, x.asked_at) = (now, now);
            }
            Phase::Requested => match find(p, x.wanted.model, x.placed_at.0, FREE) {
                Some(h) => {
                    x.placed_at = (if fits { x.home() } else { x.placed_at.0 }, x.wanted.heading);
                    p.set_position(h, x.placed_at.0);
                    p.set_heading(h, x.placed_at.1);
                    p.freeze(h);
                    settle(p, x.wanted.model, h);
                    if !self.proved {
                        self.proved = true;
                        p.log_line(&format!("first prop ready in {:.1} s, in interior {}, the player in {interior}", now - x.at, p.interior_of(h)));
                    }
                    x.phase = Phase::Ready;
                    x.at = if is_high(x.wanted.model) { now - LOOKS + SETTLES } else { now };
                }
                None if now - x.at > WAIT => {
                    lose(p, &mut self.lost, now, x.wanted.model, "was asked for and did not appear");
                    // If it shows up late, it leaves.
                    self.erase.push(Removal { model: x.wanted.model, pos: x.placed_at.0, spawns: true, until: now + GIVES_UP });
                    x.phase = Phase::New;
                }
                None => {}
            },
            Phase::Ready if drift => match find(p, x.wanted.model, x.placed_at.0, NEAR) {
                Some(h) => {
                    x.placed_at = (x.home(), x.wanted.heading);
                    p.set_position(h, x.placed_at.0);
                    p.set_heading(h, x.placed_at.1);
                    if is_high(x.wanted.model) {
                        x.at = now - LOOKS + SETTLES;
                    }
                }
                None => {
                    x.phase = Phase::New;
                    x.at = now;
                    x.times = 0;
                }
            },
            // Now and then, checks if it is still there: the game takes away what is in an interior it unloaded.
            Phase::Ready if now - x.at > LOOKS => {
                x.at = now;
                match find(p, x.wanted.model, x.placed_at.0, NEAR) {
                    Some(h) if is_high(x.wanted.model) => {
                        let (inside, should) = (p.interior_of(h), x.wanted.interior.unwrap_or(0));
                        match x.room {
                            None if should != 0 => {
                                x.times += 1;
                                x.room = Some(p.room_of(h)).filter(|r| inside != 0 && *r != 0).or((x.times > TRIES).then_some(0));
                                x.at = now - LOOKS + SETTLES;
                            }
                            Some(room) if room != 0 && inside == 0 => p.put_in_room(h, should, room),
                            _ => {}
                        }
                    }
                    // Only what is close to the player, and only if the place is really in the same interior.
                    Some(h) => {
                        let pos = x.wanted.pos;
                        if interior != 0 && distance(pos, player) < 8.0 && p.interior_of(h) == 0 && p.interior_at([pos[0], pos[1], pos[2] + 0.1]) == interior {
                            p.put_in_room(h, interior, p.room_of(me));
                        }
                    }
                    None => {
                        let (model, pos) = (x.wanted.model, x.placed_at.0);
                        if distance(pos, player) < HANDS && !is_high(model) {
                            lose(p, &mut self.lost, now, model, "left its place next to the player");
                        }
                        // If there is none here, the equal ones at this point are gone too.
                        for x in self.placed.iter_mut().filter(|x| x.phase == Phase::Ready && x.wanted.model == model && distance(x.placed_at.0, pos) < NEAR) {
                            x.gone = if now - x.asked_at < SOON { x.gone + 1 } else { 0 };
                            // One that is never found again right after it was made may be there all the same: no more of it.
                            x.phase = if x.gone < MOST { Phase::New } else { Phase::Failed };
                            (x.at, x.times, x.room) = (if x.gone < MOST { now } else { f64::MAX }, 0, None);
                        }
                    }
                }
            }
            Phase::Failed if now - x.at > 30.0 => {
                x.phase = Phase::New;
                x.times = 0;
            }
            _ => {}
        }
    }
}

/// The distance from someone to a place.
pub fn until(l: Spot, p: V3) -> f32 {
    distance([l.x, l.y, l.z], p)
}
