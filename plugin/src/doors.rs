//! The doors and garages of the places of the gang. The ones to the street have its keypad next to them and are kept open, and
//! then anyone goes through, or kept closed: those lock as soon as they close, and only open when they are told to. The ones
//! between two rooms stay wide open. How the doors work was tried in the game, at the apartment of Bayside.
//!
//! The game has two kinds of doors that look the same. A false one is painted on a wall, so what tells them apart is a ray
//! through the middle of it that only sees the map. It also locks its own doors again every time it loads the area, and
//! closes by itself, after some seconds, whatever nobody is holding open. Once the area is loaded again, its list of the
//! things around leaves some doors out: a ray finds them, and the ones with a keypad are known by their number.

use crate::bridge::{a, Aligned16, Bridge, Id, V3};
use crate::prompts::distance;
use crate::props::Prop;
use crate::world::Kind;
use std::f32::consts::PI;
use vicecrew_core::gang::{Door, THINGS, WIDE};
use vicecrew_core::keypad::{CAMERA, MIDDLE};
use vicecrew_core::ways::{self, Way};

pub const KEYPAD: &str = "prop_am_keypad_01a";
/// The keypads among the props: after the furniture.
const PIECE: usize = THINGS;
/// What a ray is told to see.
const MAP: i32 = 1;
const VEHICLES: i32 = 2;
const LOOSE: i32 = 16;
/// Meters from the player: where the doors are looked after, and where one without a keypad is looked for.
const REACH: f32 = 25.0;
const LOOKS: f32 = 3.0;
/// The same for the doors that nobody touched yet: how often, and from how far.
const SURVEYS: f64 = 1.0;
const SEES: f32 = 12.0;
/// Two leaves whose handles are this close are the two halves of one door.
const TWINS: f32 = 0.3;
/// A door that is still loading says it is none: what is not a door is asked again after this long, and the things next to
/// each other at different times, up to twice as long.
const AGAIN: f64 = 4.0;
/// To how many sides of the player: a door in front of them takes more than one of these.
const RAYS: usize = 16;
/// How close the player is to the middle of a door that they can put a keypad on.
const CLOSE: f32 = 2.5;
/// Seconds between two orders to open: the game closes in about five what nobody keeps open.
const HOLDS: f64 = 1.0;
/// Someone let in has at least these seconds, and the door waits while anybody is this close to its middle.
const PASS: f64 = 3.0;
const IN_THE_WAY: f32 = 1.5;
/// The same for a garage: there is a car to fetch, and it is longer than a person.
const PASS_BY_CAR: f64 = 20.0;
const CAR: f32 = 3.5;
/// A garage told to close only waits for who is right under it.
const UNDER: f32 = 0.9;
/// Seconds a door opened from the phone waits for whoever is still on the way to it.
const FROM_FAR: f64 = 15.0;
/// Who goes with the player still comes through behind them: from how far, and for how long.
const BEHIND: f32 = 12.0;
const WAITS: f64 = 15.0;
/// Someone of the gang at a locked door, going through.
const AT_DOOR: f32 = 1.6;
/// The widest garage that is one, in meters.
const WIDEST: f32 = 9.0;
/// The model of the keypad has its origin on the floor: lowered this much, its middle is at the height of the hand.
const LOWERED: f32 = 0.08;
/// Half its width, and the space left around it.
const HALF: f32 = 0.0725;
/// Where to look for the wall: from the edge of the leaf on, in meters, in steps.
const WALL: (f32, f32, f32) = (0.10, 0.70, 0.02);
/// How much the wall can go in or out behind the keypad, and how far it can be from the plane of a door and of a garage.
const FLAT: f32 = 0.015;
const DEPTH: [f32; 2] = [0.35, 0.8];
/// A wall that is not there may still be loading: how many times it is looked for, a second apart.
const TRIES: u8 = 5;
/// Two equal props closer than this could be mixed up: the other side of the door is better.
const APART: f32 = 0.7;

/// Two of the signs the game keeps for each door.
const LOCKED: i32 = 1;
const STUCK: i32 = 0x20_0000;

fn yes(c: Option<[u64; 4]>) -> bool {
    c.is_some_and(|c| c[0] as u32 & 0xFF != 0)
}

impl Bridge {
    /// The number the game gives to the door this thing is, if it is one.
    fn door_of(&self, h: Id) -> Option<u64> {
        if !yes(self.invoke(0xB462_B7D1_CCF5_FD3E, a().id(h))) {
            return None;
        }
        self.invoke(0x00D3_1BCE_4663_9701, a().id(h)).map(|c| c[0]).filter(|n| *n != 0)
    }
    /// The body of the door is loaded: before that, the game forgets what it is told.
    pub(crate) fn door_is_here(&self, door: u64) -> bool {
        yes(self.invoke(0x03F7_02CB_2068_322B, a().u64(door)))
    }
    pub(crate) fn door_is_locked(&self, door: u64) -> bool {
        yes(self.invoke(0x3ADE_A79D_DF95_AD81, a().u64(door)))
    }
    pub(crate) fn door_is_closed(&self, door: u64) -> bool {
        yes(self.invoke(0xEEBA_5EB6_3ACE_1175, a().u64(door)))
    }
    /// The game holds it in place: it does not move, locked or not. In the places of the story it does so to every door as
    /// soon as the area is loaded.
    pub(crate) fn door_is_stuck(&self, door: u64) -> bool {
        yes(self.invoke(0xB6A9_7E8E_E814_A32A, a().u64(door)))
    }
    fn lock_door(&self, door: u64, locked: bool, stuck: bool) {
        self.invoke(0x3952_69F1_9E3F_424E, a().u64(door).b(true).i32(LOCKED | STUCK).i32(if locked { LOCKED } else { 0 } | if stuck { STUCK } else { 0 }).i32(0));
    }
    /// Opens or closes it, at the pace of someone doing it by hand.
    fn swing_door(&self, door: u64, open: bool) {
        self.invoke(0xD861_1357_9EC7_9365, a().u64(door).f(open as u8 as f32).b(false).i32(2));
    }
    /// The two corners of a model, from its origin.
    fn corners(&self, model: u64) -> Option<[V3; 2]> {
        let (mut low, mut high) = (Aligned16([0.0; 4]), Aligned16([0.0; 4]));
        self.invoke(0x2FAB_5818_2347_222A, a().u64(model).pointer(&mut low).pointer(&mut high))?;
        let read = |v: &Aligned16| unsafe { std::ptr::read_volatile(&v.0) };
        let (l, h) = (read(&low), read(&high));
        l.iter().chain(&h).all(|v| v.is_finite()).then_some([[l[0], l[1], l[2]], [h[0], h[1], h[2]]])
    }
    /// Where the map itself, without anything on it, stops a ray, and which way that wall faces.
    pub(crate) fn wall_between(&self, from: V3, to: V3, me: Id) -> Option<(V3, V3)> {
        self.stops(from, to, me, MAP).map(|(at, normal, _)| (at, normal))
    }
    /// Nothing at all between these two: neither the map nor anything on it.
    pub(crate) fn is_clear(&self, from: V3, to: V3, me: Id) -> bool {
        self.stops(from, to, me, MAP | VEHICLES | LOOSE).is_none()
    }
    /// The things, doors among them, in sight around this point and at its height.
    fn things_around(&self, at: V3, far: f32, me: Id) -> Vec<Id> {
        let mut v: Vec<Id> = (0..RAYS).filter_map(|i| {
            let (sin, cos) = (i as f32 * 2.0 * PI / RAYS as f32).sin_cos();
            self.stops(at, [at[0] + cos * far, at[1] + sin * far, at[2]], me, LOOSE).map(|(.., h)| h)
        }).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    /// What stops a ray, of what it is told to see: where, which way that faces, and whose it is.
    fn stops(&self, from: V3, to: V3, me: Id, sees: i32) -> Option<(V3, V3, Id)> {
        const DONE: u32 = 2;
        let (mut hit, mut entity) = ([0i32; 4], [0u64; 2]);
        let (mut at, mut normal) = (Aligned16([0.0; 4]), Aligned16([0.0; 4]));
        let ray = self.invoke(0x5CE1_AA79_C886_F927, a().v3(from).v3(to).i32(sees).id(me).i32(7))?[0] as i32;
        let c = self.invoke(0xAEF7_04E2_1217_5383, a().i32(ray).pointer(&mut hit).pointer(&mut at).pointer(&mut normal).pointer(&mut entity).b(false))?;
        let (hit, entity) = unsafe { (std::ptr::read_volatile(&hit[0]), std::ptr::read_volatile(&entity)) };
        (c[0] as u32 == DONE && hit != 0).then_some(([at.0[0], at.0[1], at.0[2]], [normal.0[0], normal.0[1], normal.0[2]], entity))
    }
}

/// A door of the game, as it stands closed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    pub door: u64,
    /// The hinge, on the floor.
    pub pos: V3,
    pub heading: f32,
    /// From the hinge to the handle: negative when it is to the left.
    pub width: f32,
}

/// The two sides of a door: the one it faces, and the other.
const SIDES: [f32; 2] = [1.0, -1.0];

impl Leaf {
    fn of(d: &Door) -> Leaf {
        Leaf { door: d.id, pos: d.pos, heading: d.heading, width: d.width }
    }
    fn along(&self) -> [f32; 2] {
        [self.heading.cos(), self.heading.sin()]
    }
    /// To the side it faces.
    fn faces(&self) -> [f32; 2] {
        [-self.heading.sin(), self.heading.cos()]
    }
    /// This far along the leaf, out of its plane and over the floor.
    pub fn at(&self, along: f32, out: f32, up: f32) -> V3 {
        let (l, n) = (self.along(), self.faces());
        [self.pos[0] + l[0] * along + n[0] * out, self.pos[1] + l[1] * along + n[1] * out, self.pos[2] + up]
    }
    pub fn middle(&self) -> V3 {
        self.at(self.width / 2.0, 0.0, 1.0)
    }
    pub fn is_garage(&self) -> bool {
        self.width.abs() > WIDE
    }
    /// How far someone is from it: from its middle or, in a wider one, from the closest point that is as far from the ends as
    /// the middle of a common door.
    pub fn away(&self, p: V3) -> f32 {
        const COMMON: f32 = 1.1;
        let (l, m) = (self.along(), self.middle());
        let more = ((self.width.abs() - COMMON) / 2.0).max(0.0);
        let along = ((p[0] - m[0]) * l[0] + (p[1] - m[1]) * l[1]).clamp(-more, more);
        distance([m[0] + l[0] * along, m[1] + l[1] * along, m[2]], p)
    }
    /// The one the player can do something with.
    pub fn is_close(&self, p: V3) -> bool {
        self.away(p) < CLOSE
    }
    /// How far out of its plane something is: more than zero on the side it faces.
    fn out(&self, p: V3) -> f32 {
        let n = self.faces();
        (p[0] - self.pos[0]) * n[0] + (p[1] - self.pos[1]) * n[1]
    }
    /// On the side it faces?
    pub fn is_faced(&self, p: V3) -> bool {
        self.out(p) >= 0.0
    }
    /// Does it face the street? The side without an interior is the street. In a building that is one big interior, the
    /// side of what the gang has is the inside; without anything there, whoever puts the keypad is on the street.
    pub fn faces_out(&self, p: &Bridge, ours: &[V3], player: V3) -> bool {
        let inside = SIDES.map(|s| p.interior_at(self.at(self.width / 2.0, s * 0.6, 1.0)) != 0);
        if inside[0] != inside[1] {
            return !inside[0];
        }
        ours.iter().map(|q| self.out(*q)).find(|d| d.abs() > 0.3).map_or_else(|| self.is_faced(player), |d| d < 0.0)
    }
    /// What it is for, as it stands closed. The ones the game itself has at each place are known; of any other, the street is
    /// where there is no interior.
    fn sort(&self, p: &Bridge, me: Id, h: Id) -> Sort {
        let way = p.pos(h).and_then(ways::at);
        if way == Some(Way::Fake) || !self.is_real(p, me) {
            return Sort::Painted;
        }
        match way {
            Some(Way::Street(inside)) => return Sort::Street(inside.map(|q| [q[0], q[1], self.pos[2]])),
            Some(_) => return Sort::Hall,
            None => {}
        }
        match SIDES.map(|s| p.interior_at(self.at(self.width / 2.0, s * 0.6, 1.0)) != 0) {
            [true, true] => Sort::Hall,
            [false, false] => Sort::Yard,
            _ => Sort::Street(None),
        }
    }
    /// The other half of the same door.
    fn is_twin(&self, o: &Leaf) -> bool {
        !self.is_garage() && !o.is_garage() && distance(self.at(self.width, 0.0, 0.0), o.at(o.width, 0.0, 0.0)) < TWINS
    }
    fn read_from(p: &Bridge, h: Id) -> Option<Leaf> {
        let door = p.door_of(h)?;
        let [low, high] = p.corners(p.model_of(h))?;
        let whole = Leaf { door, pos: p.pos(h)?, heading: p.heading(h)?, width: high[0] - low[0] };
        if whole.is_garage() {
            // Its origin can be anywhere: it goes to one end, on the floor.
            return (whole.width < WIDEST).then_some(Leaf { pos: whole.at(low[0], 0.0, low[2]), ..whole });
        }
        // The origin is at the hinge: the leaf goes to the side that is longer.
        let width = if high[0] >= -low[0] { high[0] } else { low[0] };
        (width.abs() > 0.5).then_some(Leaf { width, ..whole })
    }
    /// The ones on a wall only look like doors.
    fn is_real(&self, p: &Bridge, me: Id) -> bool {
        let m = self.width / 2.0;
        p.wall_between(self.at(m, 0.6, 1.0), self.at(m, -0.6, 1.0), me).is_none()
    }

    /// Where the wall is next to the door on this side, this far from the hinge, if it is one a keypad can go on.
    fn wall(&self, p: &Bridge, me: Id, side: f32, along: f32, up: f32) -> Option<f32> {
        let deepest = DEPTH[self.is_garage() as usize];
        let (at, normal) = p.wall_between(self.at(along, side * (deepest + 0.25), up), self.at(along, side * -(deepest - 0.2), up), me)?;
        let n = self.faces();
        let depth = ((at[0] - self.pos[0]) * n[0] + (at[1] - self.pos[1]) * n[1]) * side;
        ((normal[0] * n[0] + normal[1] * n[1]) * side > 0.95 && depth.abs() < deepest).then_some(depth)
    }
    /// The keypad on this side: next to the handle if the wall is flat there, or next to the hinge.
    /// The edge is where the opening ends, from the hinge: a door of two leaves goes on to the hinge of the other.
    fn pad(&self, p: &Bridge, me: Id, side: f32, edge: f32, other: Option<&Pad>) -> Option<Pad> {
        let (from, to, step) = WALL;
        let sign = self.width.signum();
        let height = CAMERA.2 - LOWERED;
        let try_from = |edge: f32, way: f32| -> Option<Pad> {
            let places: Vec<(f32, Option<f32>)> = (0..=((to - from) / step) as usize).map(|i| {
                let along = edge + way * (from + i as f32 * step);
                (along, self.wall(p, me, side, along, height))
            }).collect();
            let many = (2.0 * HALF / step).ceil() as usize + 1;
            places.windows(many).find_map(|w| {
                let first = w[0].1?;
                let flat = |d: Option<f32>| d.is_some_and(|d| (d - first).abs() < FLAT);
                let along = (w[0].0 + w[many - 1].0) / 2.0;
                let whole = w.iter().all(|x| flat(x.1)) && [-0.1, 0.1].iter().all(|z| flat(self.wall(p, me, side, along, height + z)));
                whole.then(|| self.pad_at(p, side, along, first))
            })
        };
        let first = try_from(edge, sign);
        if first.is_some_and(|q| other.is_none_or(|o| distance(o.pos, q.pos) >= APART)) {
            return first;
        }
        // Even too close to the other one, it is better than none.
        try_from(0.0, -sign).or(first)
    }
    fn pad_at(&self, p: &Bridge, side: f32, along: f32, depth: f32) -> Pad {
        let n = self.faces().map(|v| v * side);
        let q = self.at(along, side * depth, 0.0);
        let floor = p.ground(self.at(along, side * (depth + 0.3), 1.0)).filter(|z| (z - self.pos[2]).abs() < 0.3).unwrap_or(self.pos[2]);
        // The body of the keypad is a little to one side of its origin: it is the body that goes there.
        let pos = [q[0] + n[1] * MIDDLE, q[1] - n[0] * MIDDLE, floor - LOWERED];
        let pad = Pad { pos, heading: n[0].atan2(-n[1]).rem_euclid(2.0 * PI), out: n, interior: 0 };
        Pad { interior: p.interior_at(pad.front(0.2)), ..pad }
    }
}

/// What a door is for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sort {
    Painted,
    /// Between two rooms.
    Hall,
    /// To the street. If it is known, a point on the side that is not the street.
    Street(Option<V3>),
    /// Outdoors, or of a building the player cannot go into.
    Yard,
}

/// A keypad on the wall: the origin of its model, how it is turned, and the way its front faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pad {
    pub pos: V3,
    pub heading: f32,
    pub out: [f32; 2],
    /// The interior in front of it, 0 on the street.
    pub interior: i32,
}

impl Pad {
    /// In front of its middle, this far from the wall.
    pub fn front(&self, away: f32) -> V3 {
        let n = self.out;
        [self.pos[0] + n[0] * away - n[1] * MIDDLE, self.pos[1] + n[1] * away + n[0] * MIDDLE, self.pos[2] + CAMERA.2]
    }
}

/// What the mod last told a door to do.
#[derive(Clone, Copy, Debug, Default)]
struct Hinge {
    push_at: f64,
    pushed: bool,
    /// Whether the game held it in place when the mod first had it: it does again when the mod is done with it.
    was_stuck: Option<bool>,
}

impl Hinge {
    /// Keeps it open, or closes it and only then locks it or not: true when there is nothing left to do.
    fn hold(&mut self, p: &Bridge, now: f64, door: u64, open: bool, locks: bool) -> bool {
        self.was_stuck.get_or_insert_with(|| p.door_is_stuck(door));
        self.turn(p, now, door, open, locks, false)
    }
    fn turn(&mut self, p: &Bridge, now: f64, door: u64, open: bool, locks: bool, sticks: bool) -> bool {
        if open {
            if p.door_is_locked(door) || p.door_is_stuck(door) {
                p.lock_door(door, false, false);
                self.push_at = now;
            }
            if now >= self.push_at {
                p.swing_door(door, true);
                (self.push_at, self.pushed) = (now + HOLDS, true);
            }
            return true;
        }
        if std::mem::take(&mut self.pushed) {
            p.swing_door(door, false);
        }
        if (p.door_is_locked(door), p.door_is_stuck(door)) == (locks, sticks) {
            return true;
        }
        if !p.door_is_closed(door) {
            return false;
        }
        p.lock_door(door, locks, sticks);
        true
    }
    /// The same, for the last time: told to close only once.
    fn let_go(&mut self, p: &Bridge, now: f64, door: u64, locks: bool) -> bool {
        self.pushed |= !p.door_is_closed(door) && self.push_at < f64::MAX;
        if self.pushed {
            self.push_at = f64::MAX;
        }
        self.turn(p, now, door, false, locks, self.was_stuck.unwrap_or_default())
    }
}

/// A door between two rooms, that stays open.
struct Hall {
    leaf: Leaf,
    was_free: bool,
    hinge: Hinge,
}

/// A door with a keypad, while it is near the player.
struct Known {
    /// Which one it is in the save.
    pos: V3,
    was_free: bool,
    leaf: Option<Leaf>,
    /// The other half, when it has two leaves: it does what this one does.
    twin: Option<(u64, Hinge)>,
    /// Where its hinge is, along this one.
    edge: Option<f32>,
    /// On the side it faces, and on the other; the ones still to be worked out come first.
    pads: [Option<Pad>; 2],
    pads_left: usize,
    tries: u8,
    look_at: f64,
    /// Somebody is going through: since when, and until when at least.
    pass: Option<(f64, f64)>,
    closing: bool,
    hinge: Hinge,
    said: bool,
}

impl Known {
    fn new(d: &Door) -> Self {
        Known { pos: d.pos, was_free: d.was_free, leaf: None, twin: None, edge: None, pads: [None; 2], pads_left: 2, tries: 0, look_at: 0.0, pass: None, closing: false, hinge: Hinge::default(), said: false }
    }
    /// How long it waits at least for who goes through.
    fn patience(&self) -> f64 {
        if self.leaf.is_some_and(|l| l.is_garage()) { PASS_BY_CAR } else { PASS }
    }
}

/// A door that could take a keypad, next to the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bare {
    pub leaf: Leaf,
    pub is_locked: bool,
}

/// A door to the street that has no keypad yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Untouched {
    pub leaf: Leaf,
    pub was_locked: bool,
    /// A point on the side that is not the street, if it is known.
    pub inside: Option<V3>,
    /// The number of its other half, or 0.
    pub twin: u64,
}

/// Someone who may be going through: where, and who follows the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walker {
    pub pos: V3,
    pub follows: bool,
}

#[derive(Default)]
pub struct Doors {
    known: Vec<Known>,
    /// The ones that lost their keypad and go back to what they were, and until when that is tried.
    leaving: Vec<(Known, f64)>,
    bare: Option<Bare>,
    /// The doors already looked at in this area: what each one is for.
    sorts: Vec<(u64, Sort)>,
    bare_at: f64,
    /// The ones that stay open, and the things that are not doors, in order and until when.
    halls: Vec<Hall>,
    looked: Vec<(Id, f64)>,
    survey_at: f64,
    due: f64,
    /// Where each one of the gang was in the last look.
    walkers: Vec<V3>,
}

impl Doors {
    pub fn bare(&self) -> Option<Bare> {
        self.bare
    }
    /// This door of the gang, while it is near.
    pub fn leaf(&self, i: usize) -> Option<Leaf> {
        self.known.get(i)?.leaf
    }
    pub fn is_outside(&self, g: &[Door], i: usize, p: V3) -> bool {
        self.leaf(i).zip(g.get(i)).is_some_and(|(l, d)| l.is_faced(p) == d.faces_out)
    }
    /// The same for whoever is right next to it.
    pub fn side_of(&self, g: &[Door], i: usize, p: V3) -> Option<bool> {
        self.leaf(i).filter(|l| l.is_close(p)).map(|_| self.is_outside(g, i, p))
    }
    /// The one with a keypad the player is at.
    pub fn at(&self, p: V3) -> Option<(usize, Leaf)> {
        let near = self.known.iter().enumerate().filter_map(|(i, k)| Some((i, k.leaf.filter(|l| l.is_close(p))?)));
        near.min_by(|a, b| a.1.away(p).total_cmp(&b.1.away(p)))
    }
    /// The keypad on the side of the player.
    pub fn pad(&self, i: usize, player: V3) -> Option<Pad> {
        let k = self.known.get(i)?;
        k.pads[!k.leaf?.is_faced(player) as usize]
    }

    /// Another save, or the gang is gone: nothing of before is known. The game itself takes care of its doors.
    pub fn forget(&mut self) {
        *self = Doors::default();
    }
    /// The gang keeps away for a while: the doors go back to what they were.
    pub fn let_go(&mut self, now: f64) {
        self.leaving.extend(self.known.drain(..).map(|k| (k, now + 10.0)));
        self.close_halls(now, |_| false);
        self.bare = None;
    }
    /// The ones between two rooms go back to what they were, except the ones that are still of the gang.
    pub fn close_halls(&mut self, now: f64, stays: impl Fn(V3) -> bool) {
        if self.halls.iter().all(|h| stays(h.leaf.pos)) {
            return;
        }
        let (stay, go): (Vec<Hall>, Vec<Hall>) = self.halls.drain(..).partition(|h| stays(h.leaf.pos));
        self.halls = stay;
        self.leaving.extend(go.into_iter().map(|h| {
            let l = h.leaf;
            let door = Door { id: l.door, pos: l.pos, heading: l.heading, width: l.width, open: false, faces_out: false, was_free: h.was_free, by: 0 };
            (Known { leaf: Some(l), hinge: h.hinge, ..Known::new(&door) }, now + 10.0)
        }));
    }

    /// The door is open for somebody to go through.
    pub fn lets_through(&self, i: usize) -> bool {
        self.known.get(i).is_some_and(|k| k.pass.is_some())
    }
    /// Somebody goes through now, or is still on the way. False when it is too far for the game to have it.
    pub fn pass(&mut self, now: f64, i: usize, from_far: bool) -> bool {
        self.due = 0.0;
        let Some(k) = self.known.get_mut(i).filter(|k| k.leaf.is_some()) else { return false };
        k.closing = false;
        k.pass = Some((now, now + k.patience().max(if from_far { FROM_FAR } else { 0.0 })));
        true
    }
    /// The list changed: no need to wait for the next look.
    pub fn soon(&mut self) {
        self.due = 0.0;
    }
    /// It closes now, whoever is next to it. A garage still waits for who is under it.
    pub fn shut(&mut self, now: f64, i: usize) {
        self.due = 0.0;
        if let Some(k) = self.known.get_mut(i) {
            let is_garage = k.leaf.is_some_and(|l| l.is_garage());
            k.pass = k.pass.filter(|_| is_garage).map(|_| (now - WAITS, now));
            k.closing = true;
            k.hinge.pushed = true;
            k.twin.iter_mut().for_each(|t| t.1.pushed = true);
        }
    }

    /// The keypad of a door that has none yet, on the side of the player. None without a wall for it.
    pub fn can_fit(&self, p: &Bridge, me: Id, player: V3) -> Option<Bare> {
        let b = self.bare?;
        let side = SIDES[!b.leaf.is_faced(player) as usize];
        b.leaf.pad(p, me, side, b.leaf.width, None).map(|_| b)
    }

    /// What this door is for. What the game may not have ready yet is not remembered.
    fn sort_of(&mut self, p: &Bridge, me: Id, h: Id, leaf: &Leaf) -> Sort {
        if let Some((_, sort)) = self.sorts.iter().find(|(d, _)| *d == leaf.door) {
            return *sort;
        }
        let sort = leaf.sort(p, me, h);
        if sort != Sort::Yard {
            p.log_line(&format!("door {:016X} at {:.2}, {:.2}, {:.2}: {sort:?}", leaf.door, leaf.pos[0], leaf.pos[1], leaf.pos[2]));
            self.sorts.push((leaf.door, sort));
        }
        sort
    }
    /// Looks for the doors of the place the player is at that nobody touched yet. The ones between two rooms stay open from
    /// now on; the answer is the ones to the street.
    pub fn survey(&mut self, p: &Bridge, now: f64, me: Id, player: V3, doors: &[Door], plain: &[u32], holds: impl Fn(V3) -> bool) -> Vec<Untouched> {
        if now < self.survey_at {
            return Vec::new();
        }
        self.survey_at = now + SURVEYS;
        self.looked.retain(|x| x.1 > now);
        let mut around = p.everything(Kind::Thing, player, SEES);
        around.extend(p.things_around(player, SEES, me));
        around.sort_unstable();
        around.dedup();
        let mut found: Vec<Untouched> = Vec::new();
        for h in around {
            let Err(place) = self.looked.binary_search_by_key(&h, |x| x.0) else { continue };
            let Some(leaf) = Leaf::read_from(p, h) else {
                self.looked.insert(place, (h, now + AGAIN * (1.0 + (place % 8) as f64 / 8.0)));
                continue;
            };
            let is_known = doors.iter().any(|d| d.id == leaf.door) || self.halls.iter().any(|x| x.leaf.door == leaf.door)
                || self.known.iter().any(|k| k.twin.is_some_and(|t| t.0 == leaf.door));
            if is_known || !holds(leaf.pos) || !p.door_is_here(leaf.door) {
                continue;
            }
            // How it stands closed is only known while it is closed, and the game leaves some of the street wide open.
            if !p.door_is_closed(leaf.door) {
                let way = p.pos(h).and_then(|q| ways::at(q).or_else(|| ways::under(q).filter(|_| leaf.is_garage())));
                if matches!(way, Some(Way::Street(_))) && !plain.contains(&Door::mark(leaf.door)) {
                    p.log_once(leaf.door, &format!("door {:016X} at {:.2}, {:.2}, {:.2}: the game leaves it open", leaf.door, leaf.pos[0], leaf.pos[1], leaf.pos[2]));
                    p.swing_door(leaf.door, false);
                }
                continue;
            }
            let was_locked = p.door_is_locked(leaf.door);
            match self.sort_of(p, me, h, &leaf) {
                Sort::Painted | Sort::Yard => {}
                Sort::Hall => {
                    self.leaving.retain(|(k, _)| k.pos != leaf.pos);
                    self.halls.push(Hall { leaf, was_free: !was_locked, hinge: Hinge::default() });
                }
                Sort::Street(inside) => match self.known.iter_mut().find(|k| k.leaf.is_some_and(|l| l.is_twin(&leaf))) {
                    Some(k) => {
                        k.twin = Some((leaf.door, Hinge::default()));
                        // The wall beyond the other half is one more where the keypads can go.
                        k.edge = k.leaf.map(|l| { let (a, h) = (l.along(), leaf.pos); (h[0] - l.pos[0]) * a[0] + (h[1] - l.pos[1]) * a[1] });
                        (k.pads_left, k.tries) = (2, 0);
                    }
                    None => match found.iter_mut().find(|u| u.leaf.is_twin(&leaf)) {
                        Some(u) => u.twin = leaf.door,
                        None => found.push(Untouched { leaf, was_locked, inside, twin: 0 }),
                    },
                },
            }
        }
        found
    }
    /// Another door of the area became the gang's, or stopped being: it is looked at again at once.
    pub fn survey_soon(&mut self) {
        self.survey_at = 0.0;
    }

    /// Looks for a real door without a keypad right next to the player, and not between two rooms.
    pub fn look_for_bare(&mut self, p: &Bridge, now: f64, me: Id, player: V3, doors: &[Door], wanted: bool, holds: impl Fn(V3) -> bool) {
        if now < self.bare_at {
            return;
        }
        self.bare_at = now + 0.5;
        self.bare = None;
        if !wanted {
            return;
        }
        let mut found: Vec<(Id, Leaf)> = p.things_around(player, LOOKS, me).into_iter().filter_map(|h| Some((h, Leaf::read_from(p, h)?))).collect();
        found.retain(|(_, l)| holds(l.pos) && doors.iter().all(|d| d.id != l.door) && l.is_close(player));
        found.sort_by(|a, b| a.1.away(player).total_cmp(&b.1.away(player)));
        for (h, leaf) in found {
            // An open one is not where the ray looks for it.
            if !p.door_is_here(leaf.door) || !p.door_is_closed(leaf.door) {
                continue;
            }
            if self.known.iter().any(|k| k.twin.is_some_and(|t| t.0 == leaf.door)) {
                continue;
            }
            if matches!(self.sort_of(p, me, h, &leaf), Sort::Street(_) | Sort::Yard) {
                self.bare = Some(Bare { leaf, is_locked: p.door_is_locked(leaf.door) });
                return;
            }
        }
    }

    /// Every frame. The doors follow what the gang wants of them, as long as they are loaded.
    pub fn tend(&mut self, p: &Bridge, now: f64, me: Id, player: V3, doors: &[Door], walkers: &[Walker]) {
        // One wall per frame: some thirty rays, or twice that when it is not next to the handle.
        if let Some(k) = self.known.iter_mut().find(|k| k.pads_left > 0 && k.leaf.is_some() && now >= k.look_at) {
            if let Some(l) = k.leaf {
                k.pads_left -= 1;
                let i = 1 - k.pads_left;
                k.pads[i] = l.pad(p, me, SIDES[i], k.edge.unwrap_or(l.width), k.pads[0].filter(|_| i == 1).as_ref()).or(k.pads[i]);
                if k.pads_left == 0 && k.pads.contains(&None) && k.tries < TRIES {
                    (k.pads_left, k.tries, k.look_at) = (2, k.tries + 1, now + 1.0);
                } else if k.pads_left == 0 && !std::mem::replace(&mut k.said, true) {
                    let said = k.pads.map(|q| q.map_or("no wall for it".into(), |q| format!("{:.2}, {:.2}, {:.2}", q.pos[0], q.pos[1], q.pos[2])));
                    p.log_line(&format!("door {:016X} at {:.2}, {:.2}, {:.2}, {:.2} m wide; keypads: {} | {}", l.door, l.pos[0], l.pos[1], l.pos[2], l.width.abs(), said[0], said[1]));
                }
            }
        }
        if now < self.due {
            return;
        }
        self.due = now + 0.25;
        self.match_with(now, doors);
        self.leave(p, now);
        let before = std::mem::replace(&mut self.walkers, walkers.iter().map(|w| w.pos).collect());
        for (k, d) in self.known.iter_mut().zip(doors) {
            if distance(k.pos, player) > REACH {
                // The game takes them away without a word, and brings them back as they were made.
                (k.leaf, k.twin, k.pass, k.hinge) = (None, None, None, Hinge::default());
                continue;
            }
            if !p.door_is_here(d.id) {
                continue;
            }
            // The interiors were loaded again too: the walls are looked at once more.
            let l = *k.leaf.get_or_insert_with(|| {
                k.pads_left = 2;
                Leaf::of(d)
            });
            let (middle, here) = (l.middle(), l.is_faced(player));
            let long = if l.is_garage() { CAR } else { 0.0 };
            // Who is behind and arrives at the door, or anyone of the gang who walks into it.
            let comes = |i: usize, w: &Walker| {
                let walks = before.get(i).is_none_or(|b| distance(*b, w.pos) > 0.1);
                l.away(w.pos) < AT_DOOR && if w.follows { l.is_faced(w.pos) != here && distance(player, middle) < REACH / 2.0 } else { walks }
            };
            // A garage that is kept open does not open by itself, and nobody pushes one: it does for whoever gets to it.
            let lifts = || d.open && l.is_garage() && std::iter::once(player).chain(walkers.iter().map(|w| w.pos)).any(|q| l.away(q) < IN_THE_WAY + CAR);
            if k.pass.is_none() && (!d.open && walkers.iter().enumerate().any(|(i, w)| comes(i, w)) || lifts()) {
                (k.pass, k.closing) = (Some((now, now + PASS)), false);
            }
            if let Some((since, until)) = k.pass {
                let room = if k.closing { UNDER } else { IN_THE_WAY + long };
                let busy = std::iter::once(player).chain(walkers.iter().map(|w| w.pos)).any(|q| l.away(q) < room);
                let behind = now - since < WAITS && distance(player, middle) < BEHIND
                    && walkers.iter().any(|w| w.follows && l.is_faced(w.pos) != here && distance(w.pos, middle) < BEHIND);
                if now >= until && !busy && !behind {
                    k.pass = None;
                }
            }
            let (open, locks) = (k.pass.is_some(), !d.open);
            k.hinge.hold(p, now, l.door, open, locks);
            if let Some((other, hinge)) = k.twin.as_mut().filter(|t| p.door_is_here(t.0)) {
                hinge.hold(p, now, *other, open, locks);
            }
        }
        // The game makes the ones left behind again as they were.
        self.halls.retain_mut(|h| {
            let is_near = distance(h.leaf.pos, player) < REACH;
            if is_near && p.door_is_here(h.leaf.door) {
                h.hinge.hold(p, now, h.leaf.door, true, false);
            }
            is_near
        });
    }

    /// The list of the gang changed, or another place is the headquarters.
    fn match_with(&mut self, now: f64, doors: &[Door]) {
        if self.known.len() == doors.len() && self.known.iter().zip(doors).all(|(k, d)| k.pos == d.pos) {
            return;
        }
        let mut old = std::mem::take(&mut self.known);
        for d in doors {
            let known = old.iter().position(|k| k.pos == d.pos).map(|i| old.remove(i));
            self.known.push(known.unwrap_or_else(|| Known::new(d)));
        }
        self.leaving.retain(|(k, _)| doors.iter().all(|d| d.pos != k.pos));
        self.leaving.extend(old.into_iter().map(|k| (k, now + 10.0)));
        self.bare = None;
    }
    fn leave(&mut self, p: &Bridge, now: f64) {
        self.leaving.retain_mut(|(k, until)| {
            let Some(l) = k.leaf.filter(|l| now < *until && p.door_is_here(l.door)) else { return false };
            let locks = !k.was_free;
            let rest = k.twin.as_mut().is_none_or(|(other, hinge)| !p.door_is_here(*other) || hinge.let_go(p, now, *other, locks));
            !(k.hinge.let_go(p, now, l.door, locks) && rest)
        });
    }
    /// With the gang away, only the ones that go back to what they were.
    pub fn rest(&mut self, p: &Bridge, now: f64) {
        if !self.known.is_empty() || !self.halls.is_empty() {
            self.let_go(now);
        }
        if now >= self.due && !self.leaving.is_empty() {
            self.due = now + 0.25;
            self.leave(p, now);
        }
    }

    /// The keypads that should be on the walls, for the props.
    pub fn props(&self, player: V3, far: f32) -> Vec<Prop> {
        let near = self.known.iter().enumerate().filter(|(_, k)| distance(k.pos, player) < far);
        near.flat_map(|(i, k)| {
            k.pads.iter().enumerate().filter_map(move |(side, q)| {
                q.map(|q| Prop { key_hash: (PIECE, (i * 2 + side) as u8), model: KEYPAD, pos: q.pos, heading: q.heading, interior: Some(q.interior) })
            })
        }).collect()
    }
}
