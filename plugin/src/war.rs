//! The fights for a place, in front of the player: the ones who come in three waves, the last with the boss. The way
//! they are armed, placed and sent comes from Vice Wars (MIT): see licenses/.

use crate::bridge::{Bridge, Id, V3};
use crate::cast::{walking_spot, Actor, Cast, Seen, Who};
use crate::marks::{Look, Mark};
use crate::prompts::distance;
use crate::world::Kind;
use vicecrew_core::data::{FACTIONS, WEAPONS};
use vicecrew_core::gang::Gang;
use vicecrew_core::lang::plural;
use vicecrew_core::places::PLACES;
use vicecrew_core::{tf, turf};

/// How many of them are standing at once: the game has the player's people to carry too.
const AT_ONCE: usize = 4;
/// Meters outside the ground of the place where the fight for it begins, and where the player has left it.
pub const HERE: f32 = 40.0;
const LEFT: f32 = 30.0;
/// Seconds the player can be away from it, and the longest a fight goes.
const AWAY: f64 = 25.0;
const LONGEST: f64 = 900.0;
/// Whoever runs from the fight and gets this far from the player is not coming back.
const FLED: f32 = 60.0;
/// Seconds without anyone of theirs managing to show up: the game does not let them in there.
const NOBODY: f64 = 75.0;
/// How far from the player the guards of the place are looked for, and how often.
const AROUND: f32 = 80.0;
const AGAIN: f64 = 0.5;
/// The relationship groups of the guards the game puts in the 40 places, read inside it (docs/provas.md).
pub const GUARDS: [u32; 13] = [
    3_093_063_478, 7_513_917, 3_430_773_592, 1_636_608_608, 1_699_269_297, 724_327_480, 2_356_450_831, 900_454_033, 2_611_214_534, 1_880_782_756, 3_109_012_280,
    1_795_561_638, 469_901_726,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// They came for a place of the gang.
    Defend,
    /// The gang went for a place of theirs.
    Attack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Won,
    Lost,
    /// The player left, or nobody showed up: the rules decide.
    Left,
}

/// The last order to fight given to someone. The same one is only given again when they have not fired nor moved for a
/// while: a new order cuts what they were doing, and the game says they are not fighting even while they shoot. The
/// rule comes from Vice Wars (MIT).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FightOrder {
    pub target: Option<Id>,
    at: f64,
    pos: V3,
}
/// Seconds still and without a shot until the order is given again. Who is behind cover only looks out every 10 s.
const IDLE: f64 = 15.0;

impl FightOrder {
    /// True when it has to be given now.
    pub fn is_due(&mut self, p: &Bridge, now: f64, who: &Actor, target: Id) -> bool {
        if self.target == Some(target) {
            if p.is_shooting(who.h) || distance(self.pos, who.pos) > 1.5 {
                (self.at, self.pos) = (now, who.pos);
            }
            if now - self.at < IDLE {
                return false;
            }
        }
        *self = FightOrder { target: Some(target), at: now, pos: who.pos };
        true
    }
}

/// What each of theirs does in the fight.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    /// Straight to the player.
    Goes,
    /// By the side.
    Around,
    /// Stays to defend the place, until this time.
    Holds(f64),
}
/// How long someone waits for the player at the place before going after them, and how far from its middle they stay.
const HOLDS: f64 = 45.0;
const GROUND: f32 = 14.0;

struct Foe {
    n: u16,
    part: Part,
    /// Someone of the last wave, tougher.
    boss: bool,
    ready: bool,
    order: FightOrder,
    pos: V3,
}

pub struct War {
    pub side: Side,
    pub place: u8,
    pub by: u8,
    total: usize,
    /// How many the game took away, or did not make.
    taken: usize,
    /// How many are still to come, by wave.
    waves: [usize; 3],
    wave: usize,
    foes: Vec<Foe>,
    /// The game's own guards of the place under attack who are on their feet near the player: they fight too.
    guards: Vec<Actor>,
    guards_at: f64,
    next: u16,
    began: f64,
    /// When the player left, and when somebody was last seen.
    away: Option<f64>,
    seen: f64,
    look_at: f64,
    objective: Option<(u32, String)>,
    seed: u32,
}

/// Meters to the edge of the ground of the place, on the map: negative inside.
pub fn from_edge(place: u8, pos: V3) -> f32 {
    turf::of_place(place).edge(pos)
}

/// The game's own guards who are on their feet around the player and pass the test.
pub fn guards_near(p: &Bridge, cast: &Cast, player: (Id, V3), of: impl Fn(Id, V3) -> bool) -> Vec<Actor> {
    let is_guard = |h: &Id| *h != player.0 && !cast.is_ours(*h) && GUARDS.contains(&p.side_of(*h)) && !p.is_down(*h);
    p.everything(Kind::Person, player.1, AROUND).into_iter().filter(is_guard)
        .filter_map(|h| Some(Actor { who: Who::Enemy(0), h, model: 0, pos: p.pos(h)? })).filter(|a| of(a.h, a.pos)).collect()
}

/// Three tenths, three tenths and the rest.
pub fn waves(total: usize) -> [usize; 3] {
    let third = (total * 3).div_ceil(10).min(total);
    let second = third.min(total - third);
    [third, second, total - third - second]
}

impl War {
    pub fn new(p: &Bridge, now: f64, side: Side, by: u8, place: u8, g: &Gang) -> Self {
        let total = g.force(by, place);
        p.log_line(&format!("{side:?} of {}: {} people of {} in waves of {:?}", PLACES[place as usize].name, total, FACTIONS[by as usize].name, waves(total)));
        War {
            side, place, by, total, taken: 0, waves: waves(total), wave: 0, foes: Vec::new(), guards: Vec::new(), guards_at: 0.0, next: 0, began: now, away: None, seen: now, look_at: 0.0, objective: None,
            seed: (now * 1000.0) as u32 | 1,
        }
    }

    pub fn left(&self) -> usize {
        self.waves.iter().sum::<usize>() + self.foes.len()
    }
    pub fn enemies(&self, cast: &Cast) -> Vec<Actor> {
        self.foes.iter().filter_map(|f| cast.get(Who::Enemy(f.n))).chain(self.guards.iter().copied()).collect()
    }

    /// Each guard of the place who falls is one less to come. The last one, the boss, always comes.
    fn count_the_guards(&mut self, p: &Bridge, now: f64, cast: &Cast, player: (Id, V3)) {
        if self.side != Side::Attack || now < self.guards_at {
            return;
        }
        self.guards_at = now + AGAIN;
        for a in std::mem::take(&mut self.guards) {
            if p.exists(a.h) && p.is_down(a.h) && self.waves.iter().sum::<usize>() > 1 {
                if let Some(w) = self.waves.iter_mut().find(|w| **w > 0) {
                    *w -= 1;
                }
                p.log_once(0x965, "a guard of the place fell: one less to come");
            }
        }
        let (ground, counts) = (turf::of_place(self.place), self.waves.iter().sum::<usize>() > 1);
        // When they no longer count, the quiet ones are left alone: the crew goes after the last ones of the waves.
        self.guards = guards_near(p, cast, player, |h, pos| ground.holds(pos) && (counts || p.is_fighting(h, player.0)));
    }

    /// What happened to one of theirs.
    pub fn hear(&mut self, p: &Bridge, s: Seen) {
        let (who, back) = match s {
            Seen::Died(w) => (w, false),
            // Taken away by the game, or never made: another comes in their place.
            Seen::Gone(w) | Seen::Failed(w) => (w, true),
            Seen::Arrived(_) => return,
        };
        let Who::Enemy(n) = who else { return };
        let Some(i) = self.foes.iter().position(|f| f.n == n) else { return };
        let f = self.foes.swap_remove(i);
        if back {
            p.log_once(0x960, "one of theirs left the game without a fight");
            self.taken += 1;
            self.waves[if f.boss { 2 } else { self.wave.min(2) }] += 1;
            self.wave = self.waves.iter().position(|w| *w > 0).unwrap_or(2).min(self.wave);
        }
    }

    /// Every frame. `player_down` when the player died.
    pub fn tend(&mut self, p: &Bridge, now: f64, cast: &mut Cast, player: (Id, V3), player_down: bool) -> Option<End> {
        if player_down {
            return Some(End::Lost);
        }
        if now < self.look_at {
            return None;
        }
        self.look_at = now + 0.25;
        self.count_the_guards(p, now, cast, player);
        // Who defends can still be on the way there.
        let edge = from_edge(self.place, player.1);
        let away = edge > if self.side == Side::Defend { LEFT + HERE } else { LEFT };
        self.tell(p, away || edge > LEFT);
        if self.left() == 0 {
            return Some(End::Won);
        }
        self.away = if away { self.away.or(Some(now)) } else { None };
        if self.away.is_some_and(|t| now - t > AWAY) || now - self.began > LONGEST {
            return Some(End::Left);
        }
        if !self.foes.is_empty() && self.foes.iter().any(|f| f.ready) {
            self.seen = now;
        }
        if now - self.seen > NOBODY || self.taken > self.total.max(4) {
            p.log_line("theirs do not stay in the game: the fight is decided by the rules");
            return Some(End::Left);
        }
        self.command(p, now, cast, player.0);
        let fled = |f: &Foe| f.ready && distance(f.pos, player.1) > FLED && cast.get(Who::Enemy(f.n)).is_some_and(|a| p.runs_away(a.h));
        if let Some(i) = self.foes.iter().position(fled) {
            let f = self.foes.swap_remove(i);
            p.log_once(0x967, "one of theirs ran away from the fight: one less");
            cast.send_off(p, now, Who::Enemy(f.n));
        }
        self.call(p, now, cast, player.1);
        None
    }

    /// Arms the ones who arrived and keeps them after the player.
    fn command(&mut self, p: &Bridge, now: f64, cast: &Cast, player: Id) {
        let by = &FACTIONS[self.by as usize];
        let alone = self.left() <= 2;
        for f in &mut self.foes {
            let Some(a) = cast.get(Who::Enemy(f.n)) else { continue };
            f.pos = a.pos;
            if let Part::Holds(until) = f.part {
                // The player does not come, or the others are gone: enough waiting.
                if f.ready && (now > until || alone) {
                    f.part = Part::Goes;
                    f.order = FightOrder::default();
                    p.leave_ground(a.h);
                }
            }
            if !f.ready {
                f.ready = true;
                p.take_after(a.h, by.nature);
                p.set_whole_health(a.h, if f.boss { 500 } else { 200 });
                // From the .38 to the submachine gun; the boss brings a rifle.
                let gun = WEAPONS[if f.boss { 10 } else { [1, 2, 4, 6, 3, 7][(f.n as usize + self.by as usize) % 6] }].hash;
                let given = p.give_gun(a.h, gun, false);
                p.log_once(0x961 + given as u64, &format!("gun {gun:08X} for one of {}: {given}", by.name));
                p.hold_gun(a.h, gun);
                match f.part {
                    Part::Goes => {}
                    Part::Around => p.go_around(a.h),
                    Part::Holds(_) => {
                        f.part = Part::Holds(now + HOLDS);
                        p.hold_ground(a.h, PLACES[self.place as usize].pos, GROUND);
                    }
                }
                p.log_once(0x980_0000 + f.n as u64 % 4, &format!("one of {} in the fight: {:?}", by.name, f.part));
            }
            if f.order.is_due(p, now, &a, player) {
                p.fight(a.h, player);
            }
        }
    }

    /// Brings one more of the wave, if there is room. The next wave waits for this one to be almost over.
    fn call(&mut self, p: &Bridge, now: f64, cast: &mut Cast, player: V3) {
        while self.wave < 2 && self.waves[self.wave] == 0 && self.foes.len() <= 1 {
            self.wave += 1;
        }
        // One at a time: the next one only after this one is in the game.
        if self.waves[self.wave] == 0 || self.foes.len() >= AT_ONCE || self.foes.iter().any(|f| !f.ready) {
            return;
        }
        let mut seed = self.seed;
        let mut dice = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        // Around the player when they are at the place, so that the fight comes to them.
        let spot = walking_spot(p, player, player, 28.0, 50.0, &mut dice);
        let which = (dice() * 2.0) as usize;
        self.seed = seed;
        let Some(q) = spot else {
            self.look_at = now + 0.5;
            return;
        };
        let boss = self.wave == 2 && self.waves[2] == 1;
        let models = FACTIONS[self.by as usize].models;
        let model = if boss { models[models.len() - 1] } else { models[which.min(models.len() - 2)] };
        self.waves[self.wave] -= 1;
        self.next += 1;
        cast.ask(now, Who::Enemy(self.next), model, q, (-(player[0] - q[0])).atan2(player[1] - q[1]));
        // At their place half of them defend it; one in four comes by the side; the boss comes for the player.
        let part = match self.next % 4 {
            _ if boss => Part::Goes,
            2 => Part::Around,
            1 | 3 if self.side == Side::Attack && from_edge(self.place, q) < HERE => Part::Holds(f64::MAX),
            _ => Part::Goes,
        };
        self.foes.push(Foe { n: self.next, part, boss, ready: false, order: FightOrder::default(), pos: q });
    }

    /// The line of the objective, like in a mission. `out` when the player is outside the place.
    fn tell(&mut self, p: &Bridge, out: bool) {
        let name = PLACES[self.place as usize].title();
        let left = plural("{n} left|{n} left", self.left());
        let text = match self.side {
            Side::Defend if out => tf!("Go to {place}", place = name),
            Side::Attack if out => tf!("Go back to {place}", place = name),
            Side::Defend => tf!("Defend {place}: {left}", place = name, left = left),
            Side::Attack => tf!("Take {place}: {left}", place = name, left = left),
        };
        if self.objective.as_ref().is_some_and(|(_, old)| *old == text) {
            return;
        }
        let new = p.objective(&text);
        if let Some((n, _)) = self.objective.take().filter(|(n, _)| *n != 0) {
            p.clear_objective(n);
        }
        p.log_once(0x964, &format!("objective on the screen: {new:?}"));
        self.objective = Some((new.unwrap_or(0), text));
    }

    pub fn marks(&self) -> impl Iterator<Item = Mark> + '_ {
        let by = FACTIONS[self.by as usize].title();
        self.foes.iter().filter(|f| f.ready).map(move |f| Mark { key: 0x1000 + f.n as u32, look: Look::Enemy, pos: f.pos, name: by.clone() })
    }

    pub fn hide_objective(&mut self, p: &Bridge) {
        if let Some((n, _)) = self.objective.take().filter(|(n, _)| *n != 0) {
            p.clear_objective(n);
        }
    }

    /// The fight is over: whoever is left of theirs goes away.
    pub fn close(&mut self, p: &Bridge, now: f64, cast: &mut Cast) {
        self.hide_objective(p);
        for f in self.foes.drain(..) {
            cast.send_off(p, now, Who::Enemy(f.n));
        }
        p.log_line(&format!("fight for {} over in {:.0} s, {} people in all", PLACES[self.place as usize].name, now - self.began, self.total));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_comes_in_three_waves() {
        for n in 1..=24 {
            let w = waves(n);
            assert_eq!(w.iter().sum::<usize>(), n, "{w:?}");
            assert!(w[0] >= 1 && w[0] <= n);
        }
        assert_eq!(waves(12), [4, 4, 4]);
        assert_eq!(waves(16), [5, 5, 6]);
    }
}
