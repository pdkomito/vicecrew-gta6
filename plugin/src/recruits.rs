//! People on the street who would join the gang: up to three show up near the player, with an icon on the map, and wait
//! a while for someone to talk to them.

use crate::bridge::{mm3_64, Bridge, Id, V3};
use crate::cast::{hidden_spot, Cast, Who};
use crate::crew::key_of;
use crate::marks::{Look, Mark};
use crate::focus::{Choice, Someone, REACH};
use crate::prompts::distance;
use vicecrew_core::data::LOOKS;
use vicecrew_core::gang::{Candidate, Gang};
use vicecrew_core::news::dollars;
use vicecrew_core::tf;

pub const OFFERS: usize = 3;
/// Seconds each one waits, and how far the player can go before they give up.
const WAITS: f64 = 600.0;
const GIVES_UP: f32 = 260.0;
/// Meters from which they look at the player.
const NOTICES: f32 = 6.0;
/// Tries at finding a place for the three, five per second.
const TRIES: u32 = 60;

struct Offer {
    n: u8,
    c: Candidate,
    pos: V3,
    until: f64,
    /// In the world.
    h: Option<Id>,
    /// Not to turn to the player again before this.
    turn_at: f64,
}

#[derive(Default)]
pub struct Recruits {
    list: Vec<Offer>,
    /// How many are still to be placed, and the tries left.
    missing: (usize, u32),
    next: u8,
    look_at: f64,
    seed: u32,
}

impl Recruits {
    pub fn is_blank(&self) -> bool {
        self.list.is_empty() && self.missing.0 == 0
    }
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// The player asked for people. Whoever was already waiting goes on their way.
    pub fn scout(&mut self, p: &Bridge, now: f64, cast: &mut Cast) {
        self.send_all(p, now, cast);
        self.missing = (OFFERS, TRIES);
        self.seed = (now * 1000.0) as u32 | 1;
    }
    pub fn send_all(&mut self, p: &Bridge, now: f64, cast: &mut Cast) {
        for x in self.list.drain(..) {
            cast.send_off(p, now, Who::Candidate(x.n));
        }
        self.missing = (0, 0);
    }

    /// Looks for a place for one per turn. True when it ended without anyone.
    pub fn tend(&mut self, p: &Bridge, now: f64, g: &mut Gang, cast: &mut Cast, player: V3) -> bool {
        if now < self.look_at {
            return false;
        }
        self.look_at = now + 0.2;
        let mut out = Vec::new();
        for x in &mut self.list {
            if let Some(a) = cast.get(Who::Candidate(x.n)) {
                x.pos = a.pos;
                if x.h.replace(a.h).is_none() {
                    p.stand(a.h);
                }
                // Looks at the player who comes to talk.
                if now >= x.turn_at && distance(x.pos, player) < NOTICES {
                    let to = (-(player[0] - x.pos[0])).atan2(player[1] - x.pos[1]);
                    let off = p.heading(a.h).map_or(0.0, |h| (to - h).sin().atan2((to - h).cos()).abs());
                    if off > 0.6 {
                        x.turn_at = now + 3.0;
                        p.turn_to(a.h, to);
                    }
                }
            }
            if now > x.until || distance(x.pos, player) > GIVES_UP {
                out.push(x.n);
            }
        }
        for n in out {
            self.drop_one(n);
            cast.send_off(p, now, Who::Candidate(n));
        }
        let (missing, tries) = self.missing;
        if missing == 0 {
            return false;
        }
        if tries == 0 {
            self.missing = (0, 0);
            p.log_line(&format!("recruits: {} of {OFFERS} found a place", self.list.len()));
            return self.list.is_empty();
        }
        self.missing.1 -= 1;
        let mut seed = self.seed;
        let mut dice = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        // The first one close, the others farther away.
        let (near, far) = if self.list.is_empty() { (25.0, 50.0) } else { (45.0, 90.0) };
        let spot = hidden_spot(p, player, player, near, far, &mut dice);
        self.seed = seed;
        // They stand there waiting: not in the way of the cars.
        let Some(q) = spot.filter(|q| self.list.iter().all(|x| distance(x.pos, *q) > 15.0) && !p.is_on_road(*q)) else { return false };
        let others: Vec<Candidate> = self.list.iter().map(|x| x.c.clone()).collect();
        let c = g.candidate(&others);
        self.next = self.next.wrapping_add(1) % 100;
        let facing = (-(player[0] - q[0])).atan2(player[1] - q[1]);
        cast.ask(now, Who::Candidate(self.next), mm3_64(LOOKS[c.member.look as usize % LOOKS.len()].model), q, facing);
        self.list.push(Offer { n: self.next, c, pos: q, until: now + WAITS, h: None, turn_at: 0.0 });
        self.missing.0 -= 1;
        if self.missing.0 == 0 {
            let spots: Vec<String> = self.list.iter().map(|x| format!("{:.1} {:.1} {:.1}", x.pos[0], x.pos[1], x.pos[2])).collect();
            p.log_line(&format!("recruits: {OFFERS} waiting near the player, at {}", spots.join("; ")));
        }
        false
    }

    pub fn offer(&self, n: u8) -> Option<&Candidate> {
        self.list.iter().find(|x| x.n == n).map(|x| &x.c)
    }
    /// The outfit the game gave to one of them: they join with it.
    pub fn wears(&mut self, n: u8, outfit: u32) {
        if let Some(x) = self.list.iter_mut().find(|x| x.n == n) {
            x.c.member.outfit = outfit;
        }
    }
    /// Gone: hired, dead or refused by the game.
    pub fn drop_one(&mut self, n: u8) {
        self.list.retain(|x| x.n != n);
    }
    /// Hired: from here on they are of the crew.
    pub fn hired(&mut self, n: u8, cast: &mut Cast) {
        if let Some(i) = self.list.iter().position(|x| x.n == n) {
            cast.rename(Who::Candidate(n), Who::Member(key_of(&self.list.remove(i).c.member)));
        }
    }

    pub fn marks(&self) -> impl Iterator<Item = Mark> + '_ {
        self.list.iter().filter(|x| x.h.is_some()).map(|x| Mark { key: 0x100 + x.n as u32, look: Look::Friend, pos: x.pos, name: tf!("{name} wants to join", name = x.c.member.call()) })
    }
    /// The ones close enough to be asked.
    pub fn near(&self, player: V3) -> impl Iterator<Item = Someone> + '_ {
        self.list.iter().filter(move |x| distance(x.pos, player) < REACH).filter_map(|x| Some(Someone {
            h: x.h?,
            pos: x.pos,
            name: x.c.member.call().into(),
            options: vec![(Choice::Hire(x.n), tf!("Recruit {name} ({price})", name = x.c.member.call(), price = dollars(x.c.price)))],
        }))
    }
}
