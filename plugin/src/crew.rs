//! The people of the gang in the world: who is there, what each one does and what they carry. What they produce is
//! counted by the rules of the gang, whether the player sees them or not; here it only shows.

use crate::bridge::{mm3_64, Bridge, Id, V3};
use crate::cast::{walking_spot, Actor, Cast, Who};
use crate::follow::{Follower, Lift, Offer, TO_VEHICLE};
use crate::prompts::distance;
use crate::props::{on_map, until};
use crate::furniture;
use crate::voice::{Speaker, Voices};
use crate::war::FightOrder;
use crate::world::{Kind, ALLY};
use std::collections::HashMap;
use vicecrew_core::data::{LOOKS, VEST, WEAPONS};
use vicecrew_core::gang::{Gang, Job, Member, Spot, Thing};
use vicecrew_core::places::PLACES;
use vicecrew_core::turf;

/// Meters from the headquarters where its people come and leave.
const COME: f32 = 90.0;
const LEAVE: f32 = 120.0;
/// How many can be in the world at once: each costs the game something.
pub const SHOWN: usize = 8;
const GUARDS: usize = 4;
/// Who goes with the player always comes from somewhere: they start this far, out of sight, and run.
const FROM: f32 = 60.0;
const UP_TO: f32 = 110.0;
/// Left behind this far on foot, and out of sight, they start again from there; with the player driving, they leave and
/// come back when the player gets out.
const BEHIND: f32 = 130.0;
const LEFT: f32 = 150.0;
/// The same for who comes in another vehicle.
const LOST: f32 = 400.0;
/// Another vehicle is looked for this far from who has no seat, this long after the player got in theirs, and this long
/// after the last look.
const PARKED: f32 = 35.0;
const SITS: f64 = 1.5;
const SEEKS: f64 = 3.0;
/// Seconds until another try at bringing back who was left behind, when there was no place for it.
const RETRY: f64 = 3.0;
/// Meters per second above which nobody runs after the vehicle of the player.
const MOVING: f32 = 3.0;
/// Outside a war who goes with the player only fights near them: past the first distance they go after the player, and
/// within the second they turn back to the fight. With the player in a vehicle they get in it.
const STRAYS: f32 = 35.0;
const RALLIES: f32 = 15.0;
/// With the player stopped for these seconds, whoever is this close to them goes that far, and stays away from the others.
const STOPPED: f64 = 1.5;
const ON_TOP: f32 = 1.9;
const ROOM: f32 = 3.2;
const EACH: f32 = 1.8;
/// Lines about who goes with the player, in the log of one session.
const LINES: u32 = 120;
/// Seconds to leave a gesture before it is cut.
const RISES: f64 = 1.5;
/// Seconds between two looks at who is fighting, and how much closer another enemy has to be to change the target.
const LOOK: f64 = 0.1;
const CLOSER: f32 = 12.0;
/// Seconds someone has to get to a place before being asked again.
const WALK: f64 = 30.0;
/// Meters of each stretch on the way to a place: told to go farther at once, the game has them look for a vehicle.
const STRETCH: f32 = 15.0;
/// Seconds between two orders to get out of a vehicle that is not theirs to take.
const OUT: f64 = 4.0;

const AT_BENCH: [u32; 6] = [0x6C65_611F, 0xE713_B2CA, 0x53DF_BB0E, 0xF9EA_E62C, 0x42F0_5C9B, 0x06F5_3FB5];
/// With the arms crossed, on their own feet. Almost every other gesture the game has for who waits crosses the legs,
/// holds a can or leans on something: in the middle of the street, on nothing.
const ON_WATCH: u32 = 0x209C_E39D;
const CROUCHED: [u32; 6] = [0xDD70_2D76, 0xC1FF_2052, 0x1A93_38C9, 0x0E72_6ECF, 0xA581_424F, 0x0567_F8BF];

/// What goes in the hand: model, offset from the hand and turn, in radians. Measured in the game.
struct Load {
    model: &'static str,
    offset: V3,
    turn: V3,
}
const TOOLBOX: Load = Load { model: "prop_am_toolbox_01a", offset: [0.151_81, -0.001_17, -0.090_49], turn: [-0.797_35, -0.859_16, 0.488_15] };
const JERRYCAN: Load = Load { model: "prop_am_jerrycan_01a", offset: [0.385_27, -0.117_29, -0.174_61], turn: [-1.034_51, -0.702_05, 0.520_94] };

/// The number of someone in the world. Names do not repeat in the gang.
pub fn key_of(m: &Member) -> u16 {
    m.name as u16 | (m.is_woman() as u16) << 8
}
pub fn find(g: &Gang, key: u16) -> Option<usize> {
    g.crew.iter().position(|m| key_of(m) == key)
}

/// The player, as the crew needs to know.
#[derive(Clone, Copy)]
pub struct Player {
    pub h: Id,
    pub pos: V3,
    pub interior: i32,
    pub driving: bool,
    /// The vehicle they are in, at the wheel or not.
    pub car: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Has to be told what to do.
    New,
    /// To a place, by stretches: `next` is the end of this one.
    Walking { to: V3, next: V3, since: f64, tries: u32 },
    /// Doing a gesture until this time.
    Busy(f64),
    Fighting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hands {
    Empty,
    /// The game was asked for the thing; it shows up near the person.
    Asked,
    /// This very thing: two people side by side have two equal ones.
    Full(Id),
}

/// A thing to take out of the world: this one or, if it was only asked for, the one that shows up around here.
struct Loose {
    thing: Option<Id>,
    model: &'static str,
    pos: V3,
    until: f64,
}

/// Someone the player told to stay somewhere, until told something else or left behind.
struct Wait {
    key: u16,
    job: Job,
    pos: V3,
    turn: f32,
}

struct Post {
    key: u16,
    duty: (Job, bool),
    step: Step,
    /// Which end of the way: for who carries things.
    leg: bool,
    hands: Hands,
    asked_at: (V3, f64),
    /// Where they were last seen.
    pos: V3,
    gun: Option<u8>,
    /// Still has a gun that went back to the locker. The game has no way to take one: they come back without it.
    old_gun: bool,
    /// The health they were given; zero before that.
    whole: i32,
    order: FightOrder,
    /// Fights from the seat of the vehicle of the player.
    from_seat: bool,
    /// The vehicle of the player that had no seat for them: they fight next to it, on foot.
    no_seat: Option<Id>,
    /// Not to look for another vehicle before this, nor to go to this one, which did not work.
    lift_at: f64,
    not_this: Option<Id>,
    /// For who goes with the player.
    with: Option<Follower>,
    /// Already made sure they left the gesture of before.
    up: bool,
    /// Not to be brought back, or told to get out of a vehicle, before this.
    back_at: f64,
    /// The place among the ones with the same job.
    rank: usize,
}

#[derive(Default)]
pub struct Crew {
    posts: Vec<Post>,
    waits: Vec<Wait>,
    near: bool,
    look_at: f64,
    seed: u32,
    /// Things that were put down or left in the air when their owner went away.
    loose: Vec<Loose>,
    /// A free spot near the furniture, for a headquarters without a gate.
    yard: Option<(V3, V3)>,
    /// The free floor closest to each place worked out by numbers, which may be inside a wall.
    floor: Vec<(V3, V3)>,
    fight_at: f64,
    failed: HashMap<u16, f64>,
    /// Where the player was in the last look, when, and how fast they go.
    was: (V3, f64),
    pace: f32,
    /// Where the player stopped, and since when.
    stopped: (V3, f64),
    lines: u32,
    /// Who has a part in a robbery: see `heist.rs`.
    parts: Vec<u16>,
    /// Someone with nothing in hand who is on top of the player: whoever has no gun goes for them too.
    pub brawl: Option<Id>,
    pub voices: Voices,
}

/// Of the weapons someone of the gang can have, the first one is a bat.
fn is_gun(weapon: u8) -> bool {
    weapon > 0
}

fn roll(seed: &mut u32) -> f32 {
    // xorshift32
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed >> 8) as f32 / (1 << 24) as f32
}

fn load_of(job: Job) -> &'static Load {
    if job == Job::Gather { &JERRYCAN } else { &TOOLBOX }
}

fn model_of(m: &Member) -> u64 {
    mm3_64(LOOKS[m.look as usize % LOOKS.len()].model)
}

/// Who shows up, in order of importance: who follows the player, who was told to wait, and at the headquarters who guards, makes, gathers,
/// sells and rests.
pub fn wanted(g: &Gang, at_hq: bool, waiting: &[u16]) -> Vec<usize> {
    let mut v: Vec<usize> = (0..g.crew.len()).filter(|i| g.crew[*i].follows && g.crew[*i].is_well()).collect();
    v.extend(waiting.iter().filter_map(|k| find(g, *k)));
    if at_hq {
        let most = |job: Job| match job {
            Job::Guard => GUARDS,
            Job::Make => g.benches_up().count() * 2,
            Job::Gather | Job::Sell => if g.has_place_for(job) { 2 } else { 0 },
            Job::Idle => 2,
        };
        for job in [Job::Guard, Job::Make, Job::Gather, Job::Sell, Job::Idle] {
            v.extend((0..g.crew.len()).filter(|i| g.crew[*i].works(job) && !waiting.contains(&key_of(&g.crew[*i]))).take(most(job)));
        }
    }
    v.truncate(SHOWN);
    v
}

/// Where the guard number `i` stays: the gate, next to it, and where the game's own guards of the place stand.
fn watch_post(g: &Gang, gate: Spot, i: usize) -> (V3, f32) {
    let beside = |x: f32, y: f32| on_map(gate, x, y, 0.0);
    let own = g.hq.map_or(&[][..], |h| PLACES[h.place as usize].posts);
    match i {
        0 => ([gate.x, gate.y, gate.z], gate.heading),
        1 => (beside(2.4, 0.0), gate.heading),
        _ => match own.iter().filter(|q| until(gate, **q) > 4.0).nth(i - 2) {
            // Looking out, away from the middle of the place.
            Some(q) => {
                let hq = g.hq.map_or([gate.x, gate.y, gate.z], |h| h.pos);
                (*q, (-(q[0] - hq[0])).atan2(q[1] - hq[1]))
            }
            None => (beside(if i % 2 == 0 { -2.4 } else { 4.8 }, 0.6), gate.heading),
        },
    }
}

/// Who has to fight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Calm,
    /// The guards, who follows the player and who waits for them.
    Fight,
    /// The same, outside a war: who follows the player does not let them go, and only fights with a gun.
    Answer,
    /// They came to the headquarters: whoever has a gun.
    AllHands,
}

impl Crew {
    pub fn is_near(&self) -> bool {
        self.near
    }
    pub fn shown(&self) -> usize {
        self.posts.len()
    }
    pub fn forget(&mut self) {
        *self = Self::default();
    }
    /// The place itself, or the free floor next to it.
    fn on_floor(&mut self, p: &Bridge, q: V3) -> V3 {
        if let Some((_, to)) = self.floor.iter().find(|(from, _)| distance(*from, q) < 0.05) {
            return *to;
        }
        let to = p.free_spot(q).filter(|f| (f[0] - q[0]).hypot(f[1] - q[1]) < 3.0 && (f[2] - q[2]).abs() < 1.2).unwrap_or(q);
        if self.floor.len() >= 32 {
            self.floor.remove(0);
        }
        self.floor.push((q, to));
        to
    }
    fn post(&mut self, key: u16) -> Option<&mut Post> {
        self.posts.iter_mut().find(|x| x.key == key)
    }

    /// The one who was a candidate and is already in the world: they start with the gang at once.
    pub fn joined(&mut self, key: u16) {
        self.posts.retain(|x| x.key != key);
        self.look_at = 0.0;
    }

    /// The player told this one to stay right there. On the ground of the headquarters they go back to their job instead.
    pub fn wait_here(&mut self, g: &Gang, key: u16, pos: V3, player: V3) {
        let Some(m) = find(g, key).map(|i| &g.crew[i]) else { return };
        self.waits.retain(|w| w.key != key);
        if !turf::of_hq(g).is_some_and(|a| a.holds(pos)) {
            self.waits.push(Wait { key, job: m.job, pos, turn: (-(player[0] - pos[0])).atan2(player[1] - pos[1]) });
        }
    }
    /// An order for everyone.
    pub fn nobody_waits(&mut self) {
        self.waits.clear();
    }
    fn waits(&self, key: u16) -> Option<(V3, f32)> {
        self.waits.iter().find(|w| w.key == key).map(|w| (w.pos, w.turn))
    }

    /// Someone is no longer in the world: what they carried leaves too.
    pub fn lost(&mut self, now: f64, key: u16) {
        self.put_down(now, key);
        self.posts.retain(|x| x.key != key);
    }
    /// What they carried leaves the world on the next sweep.
    fn put_down(&mut self, now: f64, key: u16) {
        let Some(x) = self.post(key) else { return };
        let (pos, thing) = match std::mem::replace(&mut x.hands, Hands::Empty) {
            Hands::Empty => return,
            Hands::Asked => (x.asked_at.0, None),
            Hands::Full(h) => (x.pos, Some(h)),
        };
        let model = load_of(x.duty.0).model;
        self.loose.push(Loose { thing, model, pos, until: now + 30.0 });
    }
    /// Someone has other things to do: what they carried is put down and, after that, they start again from here.
    fn set_aside(&mut self, now: f64, key: u16) {
        self.put_down(now, key);
        if let Some(x) = self.post(key) {
            x.step = Step::New;
        }
    }
    /// Someone from a previous load of the mod was here, maybe with something in hand.
    pub fn left_by(&mut self, now: f64, pos: V3) {
        for job in [Job::Gather, Job::Sell] {
            self.loose.push(Loose { thing: None, model: load_of(job).model, pos, until: now + 1.0 });
        }
    }
    /// Everyone is about to be taken out of the world.
    pub fn leave(&mut self, now: f64) {
        self.parts.clear();
        for key in self.posts.iter().map(|x| x.key).collect::<Vec<_>>() {
            self.lost(now, key);
        }
    }
    /// The game did not make this one: tries again much later.
    pub fn refused(&mut self, now: f64, key: u16) {
        self.posts.retain(|x| x.key != key);
        self.failed.insert(key, now + 60.0);
    }

    /// Where people come and go: the gate or, without one, a free spot near the furniture.
    fn way_out(&mut self, p: &Bridge, g: &Gang) -> Option<Spot> {
        if let Some(gate) = g.gate {
            return Some(gate);
        }
        let s = g.shelves_up().next().or(g.spot(Thing::Drums)).or(g.placed().next().map(|x| x.1))?;
        let from = [s.x, s.y, s.z + 1.0];
        if self.yard.is_none_or(|(of, _)| of != from) {
            let q = (0..8).filter_map(|i| {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                p.free_spot([from[0] + a.cos() * 9.0, from[1] + a.sin() * 9.0, from[2]])
            }).filter(|q| (q[2] - from[2]).abs() < 1.5 && distance(*q, from) < 16.0).max_by(|a, b| distance(*a, from).total_cmp(&distance(*b, from)));
            self.yard = Some((from, q.unwrap_or(on_map(s, 0.0, -3.0, 1.0))));
        }
        self.yard.map(|(_, q)| Spot { x: q[0], y: q[1], z: q[2], heading: s.heading + std::f32::consts::PI })
    }

    /// Every 0.25 s.
    pub fn tend(&mut self, p: &Bridge, now: f64, g: &Gang, cast: &mut Cast, player: Player, alert: Alert, busy: Option<Id>) {
        let calm = alert == Alert::Calm;
        if now < self.look_at {
            return;
        }
        self.look_at = now + 0.25;
        if self.seed == 0 {
            self.seed = (now * 1000.0) as u32 | 1;
        }
        self.sweep(p, now);
        self.pace = distance(player.pos, self.was.0) / (now - self.was.1).max(0.1) as f32;
        self.was = (player.pos, now);
        if distance(player.pos, self.stopped.0) > 0.5 {
            self.stopped = (player.pos, now);
        }
        let hq = g.hq.map(|h| (h.pos[0] - player.pos[0]).hypot(h.pos[1] - player.pos[1]));
        self.near = hq.is_some_and(|d| d < if self.near { LEAVE } else { COME });
        let out = if self.near { self.way_out(p, g) } else { None };
        // Left behind, hurt or with something else to do: they no longer wait.
        self.waits.retain(|w| {
            find(g, w.key).is_some_and(|i| g.crew[i].is_well() && !g.crew[i].follows && g.crew[i].job == w.job)
                && cast.knows(Who::Member(w.key)) && distance(w.pos, player.pos) < LEFT
        });
        let waiting: Vec<u16> = self.waits.iter().map(|w| w.key).collect();
        let who = wanted(g, self.near && out.is_some(), &waiting);

        // The ones who are no longer needed.
        let keys: Vec<u16> = who.iter().map(|i| key_of(&g.crew[*i])).collect();
        for a in cast.here().to_vec() {
            let Who::Member(key) = a.who else { continue };
            if keys.contains(&key) || busy == Some(a.h) {
                continue;
            }
            self.lost(now, key);
            // Near the player nobody vanishes: they walk away.
            if find(g, key).is_none() || distance(a.pos, player.pos) < 45.0 {
                cast.send_off(p, now, a.who);
            } else {
                cast.dismiss(p, now, a.who);
            }
        }
        self.posts.retain(|x| keys.contains(&x.key));

        let mut ranks: HashMap<Job, usize> = HashMap::new();
        let mut here = vec![];
        for i in who {
            let m = &g.crew[i];
            let (key, duty) = (key_of(m), (m.job, m.follows));
            let rank = if m.follows || waiting.contains(&key) { 0 } else { let n = ranks.entry(m.job).or_default(); *n += 1; *n - 1 };
            let station = if m.follows { None } else if let Some(at) = self.waits(key) { Some(at) } else { out.and_then(|o| self.station(p, g, o, m.job, rank)) };
            if !cast.knows(Who::Member(key)) {
                if self.failed.get(&key).is_some_and(|t| now < *t) || m.follows && (player.driving || player.interior != 0) {
                    continue;
                }
                let mut seed = self.seed;
                let mut dice = || roll(&mut seed);
                let born = match station {
                    // Far or out of sight, already at work; in the player's face, they come walking.
                    Some((q, turn)) if distance(q, player.pos) > 30.0 || !p.in_view(q, 1.0) => Some((q, turn)),
                    Some((q, turn)) => walking_spot(p, q, player.pos, 14.0, 28.0, &mut dice).map(|s| (s, turn)),
                    None => walking_spot(p, player.pos, player.pos, FROM, UP_TO, &mut dice).map(|s| (s, (-(player.pos[0] - s[0])).atan2(player.pos[1] - s[1]))),
                };
                self.seed = seed;
                match born {
                    Some((q, turn)) => cast.ask(now, Who::Member(key), model_of(m), q, turn),
                    None => drop(self.failed.insert(key, now + 3.0)),
                }
                continue;
            }
            let Some(actor) = cast.get(Who::Member(key)) else { continue };
            if self.post(key).is_none() {
                self.posts.push(Post {
                    key, duty, step: Step::New, leg: rank % 2 == 1, hands: Hands::Empty, asked_at: ([0.0; 3], 0.0), pos: actor.pos, gun: None, old_gun: false, whole: 0,
                    order: FightOrder::default(), from_seat: false, no_seat: None, lift_at: 0.0, not_this: None, with: None, up: false, back_at: 0.0, rank,
                });
            }
            if let Some(x) = self.post(key) {
                x.pos = actor.pos;
                if player.car.is_none() {
                    (x.no_seat, x.lift_at, x.not_this) = (None, now + SITS, None);
                }
            }
            if busy == Some(actor.h) {
                self.set_aside(now, key);
                continue;
            }
            self.dress(p, m, actor, player);
            if calm && self.post(key).is_some_and(|x| x.old_gun) && !p.in_view(actor.pos, 1.0) {
                self.lost(now, key);
                cast.dismiss(p, now, actor.who);
                continue;
            }
            // In another vehicle they have a way of their own to get there.
            let trails = m.follows && self.post(key).is_some_and(|x| x.with.as_ref().is_some_and(Follower::is_trailing));
            if m.follows && player.driving && distance(actor.pos, player.pos) > if trails { LOST } else { LEFT } && !p.in_view(actor.pos, 1.0) {
                self.say(p, m, &format!("was left {:.0} m behind the vehicle: comes back when the player is on foot", distance(actor.pos, player.pos)));
                self.lost(now, key);
                cast.dismiss(p, now, actor.who);
                continue;
            }
            let all_hands = alert == Alert::AllHands && m.weapon.is_some();
            // From the vehicle of the player they fire without getting out of it, and from the one that goes after it too,
            // unless they are at its wheel.
            let trails = trails && player.car.is_some();
            let rides = !calm && m.follows && (trails || player.car.is_some_and(|car| p.vehicle_of(actor.h) == Some(car)));
            let drives = trails && self.post(key).is_some_and(|x| x.with.as_ref().and_then(Follower::lift).is_some_and(|l| l.1 < 0));
            let on_foot = player.car.is_none() || self.post(key).is_some_and(|x| x.no_seat == player.car);
            let stays = match alert {
                _ if !m.follows => true,
                _ if rides => !drives && m.weapon.is_some_and(is_gun),
                Alert::Answer => {
                    let reach = if self.post(key).is_some_and(|x| x.step == Step::Fighting) { STRAYS } else { RALLIES };
                    (m.weapon.is_some() || self.brawl.is_some()) && on_foot && distance(actor.pos, player.pos) < reach
                }
                _ => true,
            };
            let fights = !calm && stays && (m.follows || m.job == Job::Guard || waiting.contains(&key) || all_hands);
            // In a robbery nobody makes conversation.
            if !self.parts.contains(&key) {
                here.push(Speaker { key, h: actor.h, pos: actor.pos, follows: m.follows, fights, gun: m.weapon, voice: m.voice() });
            }
            self.work(p, now, g, out, m, actor, player, rank, fights, rides);
        }
        self.voices.tend(p, now, &here, player.pos, now - self.stopped.1);
    }

    fn say(&mut self, p: &Bridge, m: &Member, what: &str) {
        self.lines += 1;
        if self.lines <= LINES {
            p.log_line(&format!("{} {what}{}", m.call(), if self.lines == LINES { "; no more lines about who goes with the player" } else { "" }));
        }
    }

    /// Side, health, gun and whatever makes someone of the gang.
    fn dress(&mut self, p: &Bridge, m: &Member, a: Actor, player: Player) {
        let side = p.side_of(player.h);
        let Some(x) = self.post(key_of(m)) else { return };
        let whole = 200 + 25 * m.level() as i32 + if m.vest { VEST } else { 0 };
        if x.whole == 0 {
            p.take_after_the_partner(a.h, m.is_woman());
            if side != 0 {
                p.take_side(a.h, side);
            }
            p.train(a.h, &ALLY, 55 + 8 * m.level() as i32);
            p.toughen(a.h);
        }
        // A new level or a vest counts right away.
        if x.whole != whole {
            x.whole = whole;
            p.set_whole_health(a.h, whole);
        }
        if x.gun != m.weapon {
            x.old_gun |= x.gun.is_some();
            x.gun = m.weapon;
            if let Some(w) = m.weapon {
                let given = p.give_gun(a.h, WEAPONS[w as usize].hash, false);
                p.log_once(0x930 + given as u64, &format!("{} got {}: the game answered {given}", m.call(), WEAPONS[w as usize].name));
            }
        }
    }

    /// Where each one works and where they face.
    fn station(&mut self, p: &Bridge, g: &Gang, out: Spot, job: Job, rank: usize) -> Option<(V3, f32)> {
        Some(match job {
            Job::Guard => {
                let (q, turn) = watch_post(g, out, rank);
                // The first one stays where the player said.
                (if rank == 0 { q } else { self.on_floor(p, q) }, turn)
            }
            Job::Make => furniture::at_work(g, job, rank)?,
            Job::Gather | Job::Sell => self.end_of_way(p, g, out, job, rank, rank % 2 == 1)?,
            // In a circle around the entrance, facing its middle.
            Job::Idle => {
                let a = 2.3 + rank as f32 * 1.1;
                (self.on_floor(p, on_map(out, a.cos() * 3.2, a.sin() * 3.2 + 1.0, 0.0)), out.heading + a + std::f32::consts::FRAC_PI_2)
            }
        })
    }
    /// Who carries things goes from the entrance (`outside`) to the drums or the shelves, and back.
    fn end_of_way(&mut self, p: &Bridge, g: &Gang, out: Spot, job: Job, rank: usize, outside: bool) -> Option<(V3, f32)> {
        let i = rank * 2 + (job == Job::Sell) as usize;
        Some(if outside { (self.on_floor(p, on_map(out, 1.2 + i as f32 * 0.8, 1.0, 0.0)), out.heading) } else { furniture::at_work(g, job, rank)? })
    }

    #[allow(clippy::too_many_arguments)]
    fn work(&mut self, p: &Bridge, now: f64, g: &Gang, out: Option<Spot>, m: &Member, a: Actor, player: Player, rank: usize, fights: bool, rides: bool) {
        let duty = (m.job, m.follows);
        let hands_full = {
            let Some(x) = self.post(key_of(m)) else { return };
            if x.duty != duty || x.rank != rank {
                if x.duty.1 && !m.follows {
                    p.stop_following(a.h);
                }
                match p.vehicle_of(a.h) {
                    Some(vehicle) => p.get_out(a.h, vehicle),
                    None => p.get_up(a.h),
                }
                self.put_down(now, key_of(m));
                if let Some(x) = self.post(key_of(m)) {
                    (x.duty, x.rank, x.step, x.with) = (duty, rank, Step::New, None);
                }
                return self.sweep(p, now);
            }
            x.hands == Hands::Asked
        };
        if hands_full {
            self.take_thing(p, now, m, a);
        }
        let waits = self.waits(key_of(m));
        // Waiting is what someone without a job does, in another place.
        let job = if waits.is_some() { Job::Idle } else { m.job };
        let place = waits.or_else(|| out.filter(|_| !m.follows).and_then(|o| match m.job {
            Job::Gather | Job::Sell => {
                let outside = self.posts.iter().find(|x| x.key == key_of(m))?.leg;
                self.end_of_way(p, g, o, m.job, rank, outside)
            }
            job => self.station(p, g, o, job, rank),
        }));
        let robs = self.has_part(key_of(m));
        let Some(x) = self.post(key_of(m)) else { return };
        if x.from_seat != (fights && rides) {
            // On the way out of the vehicle, or in: the order of before is worth nothing.
            (x.from_seat, x.order) = (fights && rides, FightOrder::default());
            p.stay_in_the_seat(a.h, x.from_seat);
        }
        if fights {
            // The war gives the orders: see `fight`. Whoever rides keeps their seat for after it.
            x.step = Step::Fighting;
            if !rides {
                x.with = None;
            }
            return;
        }
        if x.step == Step::Fighting {
            p.stop_task(a.h);
            p.stay_calm(a.h);
            x.step = Step::New;
            return;
        }
        if m.follows {
            x.step = Step::Busy(f64::MAX);
            if robs {
                // The orders come from the robbery. After it they start following again.
                x.with = None;
                return;
            }
            return self.go_along(p, now, m, a, player);
        }
        let Some((to, turn)) = place else { return };
        let there = (a.pos[0] - to[0]).hypot(a.pos[1] - to[1]) < 1.3 && (a.pos[2] - to[2]).abs() < 2.0;
        if let Some(vehicle) = p.vehicle_of(a.h).filter(|_| !matches!(x.step, Step::Busy(_))) {
            // Nobody works from inside a vehicle.
            x.step = Step::New;
            if now >= x.back_at {
                x.back_at = now + OUT;
                p.log_once(0x942, &format!("{} was in a vehicle at the headquarters: told to get out", m.call()));
                p.leave_vehicle(a.h, vehicle);
            }
            return;
        }
        match x.step {
            Step::New => {
                if there {
                    x.step = arrive(p, now, job, x, a, turn);
                } else {
                    let next = stretch(p, a.pos, to);
                    p.go_to(a.h, next, 1.0);
                    (x.step, x.up) = (Step::Walking { to, next, since: now, tries: 0 }, false);
                }
            }
            Step::Walking { to: old, next, since, tries } => {
                if there {
                    x.step = arrive(p, now, job, x, a, turn);
                } else if distance(old, to) > 1.0 {
                    x.step = Step::New;
                } else if !x.up && now - since > RISES {
                    x.up = true;
                    if p.in_gesture(a.h) {
                        p.stop_now(a.h);
                        p.go_to(a.h, next, 1.0);
                    }
                } else if next != to && distance(a.pos, next) < 3.0 {
                    let next = stretch(p, a.pos, to);
                    p.go_to(a.h, next, 1.0);
                    x.step = Step::Walking { to, next, since: now, tries };
                } else if now - since > WALK {
                    // Stuck somewhere: put there when nobody looks.
                    let next = stretch(p, a.pos, to);
                    if tries >= 1 && !p.in_view(a.pos, 1.0) && !p.in_view(to, 1.0) {
                        p.set_position(a.h, to);
                    } else {
                        p.go_to(a.h, next, 1.0);
                    }
                    x.step = Step::Walking { to, next, since: now, tries: tries + 1 };
                }
            }
            Step::Busy(until) if now >= until => {
                // Done here: to the other end, with or without something in hand.
                p.get_up(a.h);
                let takes = if m.job == Job::Gather { x.leg } else { !x.leg };
                if takes && x.hands == Hands::Empty {
                    let q = [a.pos[0], a.pos[1], a.pos[2] - 0.2];
                    if p.create(mm3_64(load_of(m.job).model), q) {
                        (x.hands, x.asked_at) = (Hands::Asked, (q, now));
                    }
                }
                x.leg = !x.leg;
                x.step = Step::New;
                if !takes && x.hands != Hands::Empty {
                    self.put_down(now, key_of(m));
                    self.sweep(p, now);
                }
            }
            Step::Busy(_) => {
                // Pushed away from the place.
                if (a.pos[0] - to[0]).hypot(a.pos[1] - to[1]) > 3.0 {
                    x.step = Step::New;
                }
            }
            Step::Fighting => {}
        }
    }

    /// One step of who goes with the player.
    fn go_along(&mut self, p: &Bridge, now: f64, m: &Member, a: Actor, player: Player) {
        let (key, away) = (key_of(m), distance(a.pos, player.pos));
        let near = player.car.filter(|_| away < TO_VEHICLE);
        let own = near.and_then(|car| self.post(key)?.with.as_ref()?.seat_in(car));
        let had = self.post(key).and_then(|x| x.with.as_ref()?.lift());
        // One seat for each, and nobody runs after a vehicle that is going.
        let still = near.filter(|_| self.pace < MOVING && had.is_none());
        let seat = own.or_else(|| still.and_then(|car| {
            let mut not: Vec<i32> = self.posts.iter().filter_map(|x| x.with.as_ref()?.seat_in(car)).collect();
            not.extend(self.post(key).and_then(|x| Some(x.with.as_ref()?.shut_out(car))).unwrap_or_default());
            // Next to the player first, and then the one on the side they are on.
            let free = (0..p.seats(car).min(8)).filter(|s| !not.contains(s) && p.is_seat_free(car, *s));
            free.min_by_key(|s| (*s > 0, *s > 0 && p.other_side(a.pos, car, *s).is_some(), *s))
        }));
        let crowds = player.car.is_none() && away < ON_TOP && now - self.stopped.1 > STOPPED;
        let room = (crowds && self.posts.iter().any(|x| x.key == key && x.with.as_ref().is_some_and(Follower::is_together))).then(|| {
            let others: Vec<V3> = self.posts.iter().filter(|x| x.key != key).map(|x| x.with.as_ref().and_then(Follower::stays_at).unwrap_or(x.pos)).collect();
            room_near(p, &player, a.pos, &others)
        }).flatten();
        let lift = had.or_else(|| self.another_vehicle(p, now, key, a, &player, seat));
        let awaited = lift.is_some_and(|(car, _)| self.posts.iter().any(|x| x.key != key && x.with.as_ref().is_some_and(|w| w.is_going_to(car))));
        let Some(x) = self.post(key) else { return };
        x.no_seat = still.filter(|_| seat.is_none());
        let with = x.with.get_or_insert_with(|| Follower::new(p, now, a));
        let on_the_way = had.map(|l| l.0).filter(|car| with.is_going_to(*car));
        let mut line = with.step(p, now, a, &player, Offer { seat, room, lift, awaited });
        if player.car.is_some() && had.is_some() && with.lift().is_none() {
            // Not right away, and not to the one they could not get in.
            (x.lift_at, x.not_this) = (now + SEEKS, on_the_way);
        }
        let lost = away > BEHIND || with.is_stuck(now, away);
        if lost && !player.driving && player.interior == 0 && now >= x.back_at && !p.in_view(a.pos, 1.0) {
            x.back_at = now + RETRY;
            let mut seed = (now * 1000.0) as u32 | 1;
            if let Some(q) = walking_spot(p, player.pos, player.pos, FROM, BEHIND - 20.0, &mut || roll(&mut seed)) {
                p.set_position(a.h, q);
                with.moved(p, now, a.h, q, &player);
                line = Some(format!("was {away:.0} m away and could not come: starts again {:.0} m from the player", distance(q, player.pos)));
            }
        }
        if let Some(line) = line {
            self.say(p, m, &line);
        }
    }

    /// For who has no seat in the vehicle of the player: a seat next to somebody of the gang who already has another one or,
    /// if nobody has, the wheel of the closest one parked around there.
    fn another_vehicle(&mut self, p: &Bridge, now: f64, key: u16, a: Actor, player: &Player, seat: Option<i32>) -> Option<Lift> {
        let car = player.car.filter(|_| player.driving && seat.is_none())?;
        let x = self.post(key)?;
        if now < x.lift_at || x.with.as_ref().is_none_or(|w| !w.is_up()) {
            return None;
        }
        x.lift_at = now + SEEKS;
        let not_this = x.not_this;
        if !p.goes_by_road(car) {
            return None;
        }
        let taken: Vec<Lift> = self.posts.iter().filter_map(|x| x.with.as_ref()?.lift()).collect();
        let is_close = |h: Id| p.pos(h).is_some_and(|q| distance(q, a.pos) < PARKED);
        let shared = taken.iter().filter(|l| l.1 < 0 && Some(l.0) != not_this && is_close(l.0)).find_map(|(other, _)| {
            (0..p.seats(*other).min(8)).map(|s| (*other, s)).find(|l| !taken.contains(l) && p.is_seat_free(l.0, l.1))
        });
        shared.or_else(|| {
            let mut around: Vec<(f32, Id)> = p.everything(Kind::Vehicle, a.pos, PARKED).into_iter().filter(|h| *h != car && Some(*h) != not_this)
                .filter_map(|h| Some((distance(p.pos(h)?, a.pos), h))).collect();
            around.sort_by(|a, b| a.0.total_cmp(&b.0));
            around.into_iter().map(|(_, h)| h).find(|h| !taken.iter().any(|l| l.0 == *h) && p.can_be_taken(*h)).map(|h| (h, -1))
        })
    }

    /// The thing asked for goes to the hand as soon as it shows up.
    fn take_thing(&mut self, p: &Bridge, now: f64, m: &Member, a: Actor) {
        let load = load_of(m.job);
        let Some((at, since)) = self.post(key_of(m)).map(|x| x.asked_at) else { return };
        let thing = p.find_first(mm3_64(load.model), at, 0.8).filter(|h| !self.is_held(*h));
        let (Some(bone), Some(thing)) = (p.hand(a.h), thing) else {
            if now - since > 6.0 {
                self.put_down(now, key_of(m));
            }
            return;
        };
        p.attach(thing, a.h, bone, load.offset, load.turn);
        if let Some(x) = self.post(key_of(m)) {
            x.hands = Hands::Full(thing);
        }
        p.log_once(0x940, &format!("{} carries {}", m.call(), load.model));
    }

    fn is_held(&self, thing: Id) -> bool {
        self.posts.iter().any(|x| x.hands == Hands::Full(thing))
    }

    /// One thing left behind per turn.
    pub fn sweep(&mut self, p: &Bridge, now: f64) {
        let Some(l) = self.loose.pop() else { return };
        let there = match l.thing {
            Some(h) if p.exists(h) => Some(h),
            Some(_) => return,
            None => p.find_ours(mm3_64(l.model), l.pos, 2.5).filter(|h| !self.is_held(*h)),
        };
        match there {
            Some(h) => p.erase(h),
            None if now < l.until => self.loose.insert(0, l),
            None => {}
        }
    }

    /// Everyone who can fight goes for the closest enemy: from the seat, in the vehicle of the player, and otherwise on foot.
    pub fn fight(&mut self, p: &Bridge, now: f64, g: &Gang, cast: &Cast, enemies: &[Actor]) {
        if now < self.fight_at {
            return;
        }
        self.fight_at = now + LOOK;
        for x in self.posts.iter_mut().filter(|x| x.step == Step::Fighting) {
            let Some(a) = cast.get(Who::Member(x.key)) else { continue };
            let away = |e: &&Actor| distance(e.pos, a.pos);
            let Some(near) = enemies.iter().filter(|e| away(e) < 80.0).min_by(|b, c| away(b).total_cmp(&away(c))) else { continue };
            let weapon = find(g, x.key).and_then(|i| g.crew[i].weapon);
            // Two about as close: stays with the one they already have. Without a gun, only who has the player in reach.
            let e = enemies.iter().find(|e| x.order.target == Some(e.h) && away(e) < away(&near) + CLOSER).unwrap_or(near);
            let e = if weapon.is_some() { e } else { enemies.iter().find(|e| self.brawl == Some(e.h)).unwrap_or(e) };
            if !x.from_seat {
                if let Some(vehicle) = p.vehicle_of(a.h) {
                    // The player got out, or this one is in another vehicle: first of all, on their feet.
                    if now >= x.back_at {
                        x.back_at = now + OUT;
                        p.leave_vehicle(a.h, vehicle);
                    }
                    x.order = FightOrder::default();
                    continue;
                }
            }
            if !x.order.is_due(p, now, &a, e.h) {
                continue;
            }
            // Whoever has their hands on the player is so close to them that nobody fires: with nothing in hand, the game has
            // them go for it with the fists.
            if let Some(w) = weapon.filter(|_| self.brawl != Some(e.h)) {
                let gun = WEAPONS[w as usize].hash;
                if p.has_gun(a.h, gun) {
                    p.hold_gun(a.h, gun);
                }
            }
            if !x.from_seat {
                p.stop_task(a.h);
            }
            p.fight(a.h, e.h);
        }
    }
    /// The next order goes out at once: a fight has just started.
    pub fn alarm(&mut self) {
        self.posts.iter_mut().for_each(|x| x.order = FightOrder::default());
        self.fight_at = 0.0;
        self.look_at = 0.0;
    }

    /// Who has a part in a robbery: they stop following the player.
    pub fn take_parts(&mut self, keys: Vec<u16>) {
        self.parts = keys;
    }
    pub fn has_part(&self, key: u16) -> bool {
        self.parts.contains(&key)
    }
    /// Has a part and already let go of everything else.
    pub fn is_free(&self, key: u16) -> bool {
        self.has_part(key) && self.posts.iter().any(|x| x.key == key && x.step == Step::Busy(f64::MAX) && x.with.is_none())
    }

    /// Who the player can talk to, whatever they are doing, unless they are fighting or in a vehicle.
    pub fn to_talk(&self, cast: &Cast, player: V3, reach: f32) -> Vec<(u16, Actor)> {
        self.posts.iter().filter(|x| x.step != Step::Fighting && !x.with.as_ref().is_some_and(Follower::is_riding))
            .filter_map(|x| cast.get(Who::Member(x.key)).map(|a| (x.key, a))).filter(|(_, a)| distance(a.pos, player) < reach).collect()
    }
    /// The ones at their job, and where: the ones who are not in the world are where their job is done.
    pub fn at_work(&self, g: &Gang, cast: &Cast) -> Vec<(u16, Job, V3)> {
        let Some(hq) = g.hq else { return Vec::new() };
        let mut ranks = [0; Job::ALL.len()];
        g.crew.iter().filter(|m| m.job != Job::Idle && m.works(m.job) && self.waits(key_of(m)).is_none()).map(|m| {
            let rank = &mut ranks[m.job as usize];
            let i = std::mem::replace(rank, *rank + 1);
            let key = key_of(m);
            let away = || match m.job {
                Job::Guard => g.gate.map(|s| watch_post(g, s, i).0),
                job => furniture::at_work(g, job, i).map(|x| x.0),
            };
            (key, m.job, cast.get(Who::Member(key)).map(|a| a.pos).or_else(away).unwrap_or_else(|| turf::door(hq.place)))
        }).collect()
    }
    /// The ones who go with the player, or wait for them, and are in the world.
    pub fn along<'a>(&'a self, cast: &'a Cast) -> impl Iterator<Item = (u16, Actor)> + 'a {
        self.posts.iter().filter(|x| x.duty.1 || self.waits(x.key).is_some()).filter_map(|x| cast.get(Who::Member(x.key)).map(|a| (x.key, a)))
    }
}

/// Where someone too close to the player goes: straight away from them or, with something in the way or somebody there, to
/// one side. Nothing in a corridor.
fn room_near(p: &Bridge, player: &Player, from: V3, others: &[V3]) -> Option<V3> {
    /// How high to look for what is in the way, from the middle of the body, how wide a body is, and how much the floor may
    /// change.
    const LOW: f32 = 0.4;
    const WIDE: f32 = 0.35;
    const STEP: f32 = 0.5;
    let me = player.pos;
    let first = (from[0] - me[0]).atan2(from[1] - me[1]);
    [0.0f32, 0.7, -0.7, 1.4, -1.4, 2.1, -2.1, 2.8].into_iter().find_map(|turn| {
        let (s, c) = (first + turn).sin_cos();
        let at = |far: f32, z: f32| [me[0] + s * far, me[1] + c * far, me[2] + z];
        let to = at(ROOM, 0.0);
        let is_free = others.iter().all(|o| distance(*o, to) > EACH) && !p.is_blocked(at(0.0, -LOW), at(ROOM + WIDE, -LOW), player.h)
            && p.ground(to).is_some_and(|z| (me[2] - z - STANDS).abs() < STEP);
        is_free.then_some(to)
    })
}
/// The middle of the body of someone standing, above the floor.
const STANDS: f32 = 1.0;

/// The place itself or, when it is far, a free spot of floor on the way there.
pub(crate) fn stretch(p: &Bridge, from: V3, to: V3) -> V3 {
    let away = distance(from, to);
    if away < STRETCH * 1.3 {
        return to;
    }
    let part = STRETCH / away;
    let q = [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * part);
    p.free_spot(q).filter(|f| distance(*f, q) < STRETCH * 0.5).unwrap_or(q)
}

/// At the place of work: faces what there is to face, and starts the gesture of who has something to do. The others
/// just stand there, like anyone.
fn arrive(p: &Bridge, now: f64, job: Job, x: &Post, a: Actor, turn: f32) -> Step {
    p.set_heading(a.h, turn);
    let of = |list: &[u32]| Some(list[(x.key as usize + x.rank) % list.len()]);
    let (which, lasts) = match job {
        Job::Make => (of(&AT_BENCH), f64::MAX),
        Job::Guard => (Some(ON_WATCH).filter(|_| x.rank % 2 == 0), f64::MAX),
        Job::Idle => (None, f64::MAX),
        Job::Gather | Job::Sell => (of(&CROUCHED), 5.0 + (x.key % 5) as f64),
    };
    match which {
        Some(which) => p.gesture(a.h, which),
        None => p.stand(a.h),
    }
    Step::Busy(now + lasts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vicecrew_core::gang::Hq;

    fn gang(jobs: &[Job]) -> Gang {
        let mut g = Gang::new(5);
        g.founded = true;
        for j in jobs {
            let mut c = g.candidate(&[]);
            c.member.job = *j;
            g.crew.push(c.member);
        }
        g
    }

    #[test]
    fn who_follows_comes_first_and_never_more_than_eight() {
        let mut g = gang(&[Job::Guard; 12]);
        g.crew[11].follows = true;
        g.crew[0].hurt = 60;
        assert_eq!(wanted(&g, false, &[]), [11]);
        let v = wanted(&g, true, &[]);
        assert_eq!((v[0], v.len()), (11, 1 + GUARDS));
        assert!(!v.contains(&0), "who is hurt stays home");
        let mut g = gang(&[Job::Guard, Job::Make, Job::Gather, Job::Sell, Job::Idle, Job::Guard, Job::Make, Job::Gather, Job::Sell, Job::Idle]);
        assert!(wanted(&g, true, &[]).iter().all(|i| matches!(g.crew[*i].job, Job::Guard | Job::Idle)), "without the furniture there is no work to show");
        for t in [Thing::Shelf(0), Thing::Drums, Thing::Bench(0)] {
            g.put(t, Some(Spot::default()));
        }
        assert_eq!(wanted(&g, true, &[]).len(), SHOWN);
        // Who was told to wait shows up once, wherever the player is.
        let told = key_of(&g.crew[3]);
        assert_eq!(wanted(&g, false, &[told]), [3]);
        assert_eq!(wanted(&g, true, &[told]).iter().filter(|i| **i == 3).count(), 1);
    }

    #[test]
    fn guards_spread_over_the_place() {
        for place in 0..40u8 {
            let mut g = gang(&[Job::Guard; 4]);
            g.settle(Hq { place, pos: PLACES[place as usize].pos });
            let q = PLACES[place as usize].posts.first().copied().unwrap_or(PLACES[place as usize].pos);
            let gate = Spot { x: q[0], y: q[1], z: q[2], heading: 1.0 };
            let v: Vec<V3> = (0..GUARDS).map(|i| watch_post(&g, gate, i).0).collect();
            for (i, a) in v.iter().enumerate() {
                assert!(v[..i].iter().all(|b| distance(*a, *b) > 1.5), "{}: {v:?}", PLACES[place as usize].name);
            }
        }
    }

    #[test]
    fn everyone_has_a_number_of_their_own() {
        let g = gang(&[Job::Idle; 20]);
        let mut keys: Vec<u16> = g.crew.iter().map(key_of).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 20);
        assert_eq!(find(&g, key_of(&g.crew[7])), Some(7));
    }
}
