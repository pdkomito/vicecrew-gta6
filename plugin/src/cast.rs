//! The people the mod puts in the game. The game makes each one some frames after being asked and does not say which
//! one it is: it is found by the model, at the place where it was asked for, among the ones who were not there before.
//! One at a time, so that two never get mixed up. The handle of a person stays good to ask whether they still exist.

use crate::bridge::{Bridge, Id, V3};
use crate::prompts::distance;
use crate::world::Kind;
use std::collections::VecDeque;

/// Seconds the model has to load, and the person to show up. In the game they took 0.4 to 0.7 s.
const LOADS: f64 = 8.0;
const SHOWS: f64 = 5.0;
const TRIES: u32 = 3;
/// Where the one just made is looked for, in meters.
const NEAR: f32 = 3.0;
/// Seconds until someone who looks like one more of the streets is taken for the one asked for.
const DOUBT: f64 = 2.0;
/// How long someone asked for and no longer wanted is waited for, to be sent away.
const STRAY: f64 = 20.0;
/// The dead leave when the player is this far, or after this long out of sight.
const FAR: f32 = 70.0;
const REST: f64 = 90.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    /// The name of someone of the gang: see `name_of`.
    Member(u16),
    Candidate(u8),
    Enemy(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Arrived(Who),
    Died(Who),
    /// The game took them away without a death.
    Gone(Who),
    /// The game did not make them.
    Failed(Who),
}

#[derive(Clone, Copy, Debug)]
pub struct Actor {
    pub who: Who,
    pub h: Id,
    pub model: u64,
    pub pos: V3,
}

enum Stage {
    Loading,
    Asked { before: Vec<Id> },
}

struct Asked {
    who: Who,
    model: u64,
    pos: V3,
    heading: f32,
    stage: Stage,
    since: f64,
    look_at: f64,
    tries: u32,
}

struct Stray {
    model: u64,
    pos: V3,
    before: Vec<Id>,
    until: f64,
}

struct Leaving {
    h: Id,
    since: f64,
    /// Already checked: they really left what they were doing.
    up: bool,
}

#[derive(Default)]
pub struct Cast {
    asked: VecDeque<Asked>,
    here: Vec<Actor>,
    strays: Vec<Stray>,
    /// The dead, and the ones sent away: they walk off and leave the game out of sight.
    leaving: Vec<Leaving>,
    look_at: f64,
    clean_at: f64,
    pub made: u32,
}

impl Cast {
    pub fn get(&self, who: Who) -> Option<Actor> {
        self.here.iter().find(|x| x.who == who).copied()
    }
    pub fn here(&self) -> &[Actor] {
        &self.here
    }
    pub fn is_ours(&self, h: Id) -> bool {
        self.here.iter().any(|x| x.h == h)
    }
    /// May be someone asked for who has just come and was not noticed yet.
    pub fn is_expected(&self, p: &Bridge, h: Id) -> bool {
        let coming = self.asked.iter().filter(|x| matches!(x.stage, Stage::Asked { .. })).map(|x| (x.model, x.pos)).chain(self.strays.iter().map(|s| (s.model, s.pos)));
        let coming: Vec<_> = coming.collect();
        if coming.is_empty() {
            return false;
        }
        let model = p.model_of(h);
        coming.iter().any(|x| x.0 == model && p.pos(h).is_some_and(|q| distance(q, x.1) < NEAR + 1.0))
    }
    /// In the game, or on the way.
    pub fn knows(&self, who: Who) -> bool {
        self.get(who).is_some() || self.asked.iter().any(|x| x.who == who)
    }
    pub fn is_blank(&self) -> bool {
        self.here.is_empty() && self.asked.is_empty() && self.strays.is_empty() && self.leaving.is_empty()
    }
    pub fn how_many(&self) -> usize {
        self.here.len() + self.asked.len()
    }

    pub fn ask(&mut self, now: f64, who: Who, model: u64, pos: V3, heading: f32) {
        if !self.knows(who) {
            self.asked.push_back(Asked { who, model, pos, heading, stage: Stage::Loading, since: now, look_at: now, tries: 0 });
        }
    }

    /// Changes who someone is: a candidate becomes one of the gang.
    pub fn rename(&mut self, from: Who, to: Who) {
        if let Some(x) = self.here.iter_mut().find(|x| x.who == from) {
            x.who = to;
        }
    }

    /// Not wanted anymore: out of the game at once.
    pub fn dismiss(&mut self, p: &Bridge, now: f64, who: Who) {
        self.stop_asking(now, who);
        if let Some(i) = self.here.iter().position(|x| x.who == who) {
            let x = self.here.swap_remove(i);
            if p.exists(x.h) {
                p.erase_person(x.h);
            }
        }
    }
    /// Walks away, and leaves the game when nobody is looking.
    pub fn send_off(&mut self, p: &Bridge, now: f64, who: Who) {
        self.stop_asking(now, who);
        if let Some(i) = self.here.iter().position(|x| x.who == who) {
            let x = self.here.swap_remove(i);
            if p.exists(x.h) {
                p.stop_following(x.h);
                p.get_up(x.h);
                p.wander(x.h);
                self.leaving.push(Leaving { h: x.h, since: now, up: false });
            }
        }
    }
    fn stop_asking(&mut self, now: f64, who: Who) {
        if let Some(i) = self.asked.iter().position(|x| x.who == who) {
            let Some(x) = self.asked.remove(i) else { return };
            if let Stage::Asked { before } = x.stage {
                self.strays.push(Stray { model: x.model, pos: x.pos, before, until: now + STRAY });
            }
        }
    }

    /// Another save was loaded: nobody from before is in the game. The ones on the way may still come.
    pub fn forget(&mut self, now: f64) {
        while let Some(who) = self.asked.front().map(|x| x.who) {
            self.stop_asking(now, who);
        }
        (self.here, self.leaving) = Default::default();
    }
    /// Everyone out, now.
    pub fn erase_all(&mut self, p: &Bridge, now: f64) {
        for h in self.here.iter().map(|x| x.h).chain(self.leaving.iter().map(|x| x.h)) {
            if p.exists(h) {
                p.erase_person(h);
            }
        }
        self.forget(now);
    }

    /// Every frame. What happened to whom.
    pub fn tend(&mut self, p: &Bridge, now: f64, player: V3) -> Vec<Seen> {
        let mut seen = Vec::new();
        // The game may take someone away at any frame: whoever is in the list can be used until the next one.
        self.here.retain(|x| {
            let stays = p.exists(x.h);
            if !stays {
                seen.push(Seen::Gone(x.who));
            }
            stays
        });
        if now >= self.look_at {
            self.look_at = now + 0.25;
            self.look(p, now, &mut seen);
        }
        if now >= self.clean_at {
            self.clean_at = now + 0.5;
            self.clean(p, now, player);
        }
        self.next(p, now, &mut seen);
        seen
    }

    fn look(&mut self, p: &Bridge, now: f64, seen: &mut Vec<Seen>) {
        let leaving = &mut self.leaving;
        self.here.retain_mut(|x| {
            if let Some(pos) = p.pos(x.h) {
                x.pos = pos;
            }
            if p.is_down(x.h) {
                seen.push(Seen::Died(x.who));
                leaving.push(Leaving { h: x.h, since: now, up: true });
                return false;
            }
            true
        });
    }

    /// The ones who come after nobody wants them anymore. One per call.
    pub fn send_strays_away(&mut self, p: &Bridge, now: f64) {
        if let Some(s) = self.strays.pop() {
            match self.find(p, s.model, s.pos, &s.before, true) {
                Some(h) => p.erase_person(h),
                None if now < s.until => self.strays.insert(0, s),
                None => {}
            }
        }
    }

    /// One stray and one of the ones leaving per turn.
    fn clean(&mut self, p: &Bridge, now: f64, player: V3) {
        self.send_strays_away(p, now);
        if self.leaving.is_empty() {
            return;
        }
        let mut x = self.leaving.remove(0);
        if !p.exists(x.h) {
            return;
        }
        if !x.up && now - x.since > 1.5 {
            x.up = true;
            if p.in_gesture(x.h) {
                p.stop_now(x.h);
                p.wander(x.h);
            } else if let Some(vehicle) = p.vehicle_of(x.h) {
                p.get_out(x.h, vehicle);
            }
        }
        let pos = p.pos(x.h).unwrap_or(player);
        let away = distance(pos, player);
        if away > FAR || now - x.since > REST && away > 15.0 && !p.in_view(pos, 1.0) {
            p.erase_person(x.h);
        } else {
            self.leaving.push(x);
        }
    }

    /// The one just made. The game's own guards have the same models: `sure` wants a sign that it is not one of them.
    fn find(&self, p: &Bridge, model: u64, pos: V3, before: &[Id], sure: bool) -> Option<Id> {
        let known = |h: &Id| before.contains(h) || self.is_ours(*h) || self.leaving.iter().any(|x| x.h == *h);
        let new: Vec<Id> = p.around(Kind::Person, model, pos, NEAR).into_iter().filter(|h| !known(h)).collect();
        new.iter().find(|h| !p.is_visible(**h) || p.is_of_script(**h)).or(new.first().filter(|_| !sure)).copied()
    }

    fn next(&mut self, p: &Bridge, now: f64, seen: &mut Vec<Seen>) {
        let Some(mut x) = self.asked.pop_front() else { return };
        if now < x.look_at {
            self.asked.push_front(x);
            return;
        }
        match &x.stage {
            Stage::Loading => {
                x.look_at = now + 0.1;
                // It is made even without an answer about the model: the game may still have it.
                if !p.load_model(x.model) && now - x.since < LOADS {
                    self.asked.push_front(x);
                    return;
                }
                let before = p.around(Kind::Person, x.model, x.pos, NEAR + 1.0);
                x.tries += 1;
                let taken = p.create_person(x.model, x.pos, x.heading);
                (x.since, x.look_at) = (now, now + 0.2);
                if taken {
                    x.stage = Stage::Asked { before };
                    self.asked.push_front(x);
                } else {
                    self.fail(p, now, x, seen);
                }
            }
            Stage::Asked { before } => {
                if let Some(h) = self.find(p, x.model, x.pos, before, now - x.since < DOUBT) {
                    p.log_once(0x901, &format!("someone just made: visible {}, of a script {}", p.is_visible(h), p.is_of_script(h)));
                    p.claim(h);
                    p.stop_model(x.model);
                    self.made += 1;
                    p.log_once(0x900, &format!("first person of the mod in the game in {:.2} s", now - x.since));
                    self.here.push(Actor { who: x.who, h, model: x.model, pos: x.pos });
                    seen.push(Seen::Arrived(x.who));
                } else if now - x.since < SHOWS {
                    x.look_at = now + 0.15;
                    self.asked.push_front(x);
                } else {
                    if let Stage::Asked { before } = std::mem::replace(&mut x.stage, Stage::Loading) {
                        self.strays.push(Stray { model: x.model, pos: x.pos, before, until: now + STRAY });
                    }
                    self.fail(p, now, x, seen);
                }
            }
        }
    }

    fn fail(&mut self, p: &Bridge, now: f64, mut x: Asked, seen: &mut Vec<Seen>) {
        if x.tries < TRIES {
            // Others go first.
            (x.since, x.look_at) = (now, now + 0.5);
            self.asked.push_back(x);
            return;
        }
        p.stop_model(x.model);
        p.log_once(x.model, &format!("the game did not make {:?}, model {:016X}, at {:.1}, {:.1}, {:.1}", x.who, x.model, x.pos[0], x.pos[1], x.pos[2]));
        seen.push(Seen::Failed(x.who));
    }
}

/// A free spot of floor around `center` where the player does not see someone show up. `roll` gives numbers
/// from 0 to 1. None when every one of the tries fell in a bad place: ask again in another frame.
pub fn hidden_spot(p: &Bridge, center: V3, player: V3, near: f32, far: f32, roll: &mut dyn FnMut() -> f32) -> Option<V3> {
    for _ in 0..10 {
        let (turn, away) = (roll() * std::f32::consts::TAU, near + roll() * (far - near));
        let Some(q) = p.free_spot([center[0] + turn.cos() * away, center[1] + turn.sin() * away, center[2]]) else { continue };
        let flat = (q[0] - center[0]).hypot(q[1] - center[1]);
        if (q[2] - center[2]).abs() > (far * 0.12).max(6.0) || flat < near * 0.6 || flat > far * 1.3 || distance(q, player) < near.min(14.0) {
            continue;
        }
        if !p.in_view(q, 1.0) {
            return Some(q);
        }
    }
    None
}

/// The same, for who has to walk from there to `center`: not on another roof, with a street in between to fall on.
pub fn walking_spot(p: &Bridge, center: V3, player: V3, near: f32, far: f32, roll: &mut dyn FnMut() -> f32) -> Option<V3> {
    let q = hidden_spot(p, center, player, near, far, roll)?;
    if is_floor_all_the_way(p, q, center) {
        return Some(q);
    }
    p.log_once(0x968, "a place on the other side of a gap was left aside: nobody comes from there");
    None
}

/// No edge to fall from between the two. Whoever starts lower than the end of the way only has to climb.
fn is_floor_all_the_way(p: &Bridge, from: V3, to: V3) -> bool {
    const STEP: f32 = 4.0;
    const FALL: f32 = 5.0;
    let steps = ((to[0] - from[0]).hypot(to[1] - from[1]) / STEP) as i32;
    (1..steps).all(|i| {
        let at = |k: usize| from[k] + (to[k] - from[k]) * i as f32 / steps as f32;
        p.ground([at(0), at(1), at(2) + 1.0]).is_none_or(|z| z > at(2).min(from[2]) - FALL)
    })
}
