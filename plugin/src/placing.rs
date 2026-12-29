//! Choosing where the furniture of the headquarters goes. In front of a wall, a piece begins with its back to it. When all that
//! is missing goes at once, each piece begins next to the last one, along the wall and around the corner, up to where no other
//! fits; the rest goes from another spot.

use crate::bridge::{Id, V3};
use crate::game::Mod;
use crate::keys::{Key, COUNT};
use crate::prompts::distance;
use crate::props::{on_map, until};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use vicecrew_core::gang::{Gang, Spot, Thing};
use vicecrew_core::lang::t;
use vicecrew_core::{tf, turf};

/// How far from the player a piece goes while its place is being chosen: one alone, and one of a row, which goes on along the
/// wall. The choice is canceled a little beyond.
const REACH: f32 = 7.0;
const ROW: f32 = 12.0;
const BEYOND: f32 = 1.5;
/// The most the floor changes between one place and the next, in meters. More than this is a table, a wall or a hole.
const STEP: f32 = 0.45;
/// Seconds without moving after which the next move starts slowly again.
const SLOW_AGAIN: f64 = 0.3;
/// Where a piece begins when there is no wall this close, or a little closer or farther when that is taken.
const AHEAD: [f32; 3] = [2.2, 3.4, 1.4];
const WALL: f32 = 4.0;
/// A row goes to the walls of a large room too.
const ROW_WALL: f32 = 8.0;
/// Walls are looked for all around the player, this many ways, and first the ones in sight.
const WAYS: i32 = 24;
const IN_SIGHT: f32 = 1.1;
/// The height at which walls are looked for: over a table, under a high window. A wall also goes up to the top of a locker: less
/// than that is the side of a platform.
const EYES: f32 = 1.2;
const TALL: f32 = 1.8;
/// Between the back of a piece and the wall.
const AIR: f32 = 0.02;
/// How much a wall can go in or out behind a piece, and how close to one a piece is put against it.
const FLAT: f32 = 0.12;
const SNAPS: f32 = 0.25;
/// Where what is in the way of a piece is looked for, over the floor: a box, and what stands or leans there.
const LOW: f32 = 0.3;
const HIGH: f32 = 1.0;
/// The top of the room it needs, and what may lie on the floor under it.
const TOP: f32 = 1.9;
const LITTER: f32 = 0.15;
/// How much the floor may change under one piece, and the room in front of it for who uses it.
const LEVEL: f32 = 0.1;
const TO_USE: f32 = 0.6;
/// Far from the walls, the room to walk behind it.
const BEHIND: f32 = 0.9;
/// With a door, a window or another piece in the way, it looks for room to the side, in steps.
const SIDE: f32 = 0.35;
const STEPS: i32 = 34;
/// The player has to walk this far for what had no room to be looked for again.
const MOVED: f32 = 1.0;
/// A piece is seen a little to the right of the player. When it comes to the hand out of sight, or with the player in front, the
/// camera goes to it in this many seconds.
const TURN: f64 = 0.4;
const ON_THE_LEFT: std::ops::Range<f32> = 0.2..0.5;
const ON_THE_RIGHT: std::ops::Range<f32> = -0.5..-0.1;
const TO_THE_RIGHT: f32 = 0.25;
const TO_THE_LEFT: f32 = 0.35;
/// About where the camera is from the player: how far behind, and over the middle of the body.
const CAMERA: (f32, f32) = (2.6, 0.7);
const A_LITTLE_DOWN: f32 = -0.15;

/// All that is missing, one after the other.
pub(crate) struct Row {
    /// Which one it is, and of how many.
    n: usize,
    total: usize,
    /// The sizes that have no room around this place anymore.
    full: Vec<[f32; 4]>,
    from: V3,
}

/// Between one piece of a row and the next: where the last one went, and if that was against a wall.
pub(crate) struct Seek {
    row: Row,
    last: Option<(Thing, Spot, bool)>,
}

/// The way of the camera to a piece: the heading, and how far up it looks.
#[derive(Clone, Copy)]
struct Turn {
    since: f64,
    from: (f32, f32),
    to: (f32, f32),
}

pub(crate) struct Placing {
    pub thing: Thing,
    pub spot: Spot,
    /// The arrows go along the wall, as the player sees it at the start.
    front: f32,
    /// How many moves in a row, and the last one: with the key held it goes faster and faster.
    run: (u8, f64),
    row: Option<Row>,
    turn: Option<Turn>,
}

impl Placing {
    fn reach(&self) -> f32 {
        if self.row.is_some() { ROW } else { REACH }
    }
}

/// Zero, and then further and further to each side.
fn sideways() -> impl Iterator<Item = f32> {
    (0..STEPS).map(|i| swing(i) * SIDE)
}
/// 0, 1, -1, 2, -2...
fn swing(i: i32) -> f32 {
    (if i % 2 == 0 { -1.0 } else { 1.0 }) * ((i + 1) / 2) as f32
}
/// Every way around `look`: the closest ones first.
fn around(look: f32) -> impl Iterator<Item = (f32, bool)> {
    (0..WAYS).map(|i| swing(i) * TAU / WAYS as f32).map(move |turn| (look + turn, turn.abs() < IN_SIGHT))
}
/// The quarter turn of `heading` closest to where the player looks.
fn seen_from(heading: f32, look: f32) -> f32 {
    heading + ((look - heading) / FRAC_PI_2).round() * FRAC_PI_2
}
/// The short way from one heading to another.
fn turn_to(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}
/// With the back to a wall: where it was hit, and which way it faces. Nothing for a floor or a ramp.
fn against(hit: V3, normal: V3, floor: f32, thing: Thing) -> Option<Spot> {
    (normal[2].abs() < 0.35).then(|| Spot { x: hit[0], y: hit[1], z: floor, heading: normal[0].atan2(-normal[1]) }.moved(0.0, -thing.size()[2] - AIR))
}
/// How far to the right of a spot something is.
fn to_the_right(of: Spot, q: V3) -> f32 {
    let (s, c) = of.heading.sin_cos();
    (q[0] - of.x) * c + (q[1] - of.y) * s
}
/// How far to the back.
fn to_the_back(of: Spot, q: V3) -> f32 {
    let (s, c) = of.heading.sin_cos();
    (q[1] - of.y) * c - (q[0] - of.x) * s
}

impl Mod {
    /// Which way the player is looking.
    fn view(&self, who: Id) -> f32 {
        self.p.camera().map(|c| c.0).or_else(|| self.p.heading(who)).unwrap_or(0.0)
    }
    /// The way the camera has to go to show a piece, if it does not show it already.
    fn show(&self, thing: Thing, spot: Spot, who: Id, pos: V3) -> Option<Turn> {
        let from = self.p.camera()?;
        let way = (pos[0] - spot.x).atan2(spot.y - pos[1]);
        let off = turn_to(from.0, way);
        let seen = ON_THE_LEFT.contains(&off) || ON_THE_RIGHT.contains(&off) || until(spot, pos) < 1.0;
        // To the left when something hides it from the camera on this side.
        let piece = on_map(spot, 0.0, -thing.size()[3] - 0.1, 1.0);
        let is_free = |side: &f32| {
            let (s, c) = (way + side).sin_cos();
            self.p.is_clear([pos[0] + s * CAMERA.0, pos[1] - c * CAMERA.0, pos[2] + CAMERA.1], piece, who)
        };
        let side = || [TO_THE_RIGHT, -TO_THE_LEFT].into_iter().find(is_free).unwrap_or(TO_THE_RIGHT);
        (!seen).then(|| Turn { since: self.now, from, to: (from.0 + turn_to(from.0, way + side()), A_LITTLE_DOWN) })
    }
    /// Every frame, up to where it goes.
    fn turn_the_camera(&mut self, who: Id) {
        let Some(m) = &mut self.placing else { return };
        let (Some(turn), Some(heading)) = (m.turn, self.p.heading(who)) else { return };
        let k = ((self.now - turn.since) / TURN).min(1.0) as f32;
        let k = k * k * (3.0 - 2.0 * k);
        let at = |a: f32, b: f32| a + (b - a) * k;
        self.p.turn_camera(turn_to(heading, at(turn.from.0, turn.to.0)), at(turn.from.1, turn.to.1));
        m.turn = m.turn.filter(|_| k < 1.0);
    }
    /// The floor there, if it is the one the player is on.
    fn floor_at(&self, x: f32, y: f32, pos: V3) -> f32 {
        let feet = pos[2] - 1.0;
        self.p.ground([x, y, pos[2]]).filter(|z| (z - feet).abs() < STEP).unwrap_or(feet)
    }
    fn fits(g: &Gang, thing: Thing, at: &Spot, pos: V3, reach: f32) -> bool {
        until(*at, pos) <= reach && turf::of_hq(g).is_none_or(|a| a.holds([at.x, at.y, at.z])) && !g.placed().any(|(t, s)| t != thing && thing.crowds(*at, t, s))
    }
    /// The same place with its back to the wall that is there, if there is one behind all of it.
    fn flush(&self, thing: Thing, at: Spot, who: Id) -> Option<Spot> {
        let found = self.back_to(thing, at, who)?;
        // How far the wall is only counts from who is already straight with it.
        if turn_to(at.heading, found.heading).abs() < 0.01 { Some(found) } else { self.back_to(thing, Spot { heading: found.heading, ..at }, who) }
    }
    fn back_to(&self, thing: Thing, at: Spot, who: Id) -> Option<Spot> {
        let [left, right, back, _] = thing.size();
        let wall = |x: f32, up: f32| {
            let (hit, normal) = self.p.wall_between(on_map(at, x, -0.9, up), on_map(at, x, back + 0.4, up), who)?;
            let (s, c) = at.heading.sin_cos();
            (normal[0] * s - normal[1] * c > 0.96).then(|| (to_the_back(at, hit), normal))
        };
        let middle = (right - left) / 2.0;
        let (a, b, c, over) = (wall(0.04 - left, EYES)?, wall(middle, EYES)?, wall(right - 0.04, EYES)?, wall(middle, TALL)?);
        let all = [a.0, b.0, c.0, over.0];
        let (near, far) = all.into_iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
        (far - near < FLAT).then(|| Spot { heading: b.1[0].atan2(-b.1[1]), ..at.moved(0.0, near - back - AIR) })
    }
    /// The same place on the floor that is there, if the piece has room for all of it: that floor is level, nothing of the game
    /// is in the way or right in front, and no wall hides it from the player.
    fn with_room(&self, thing: Thing, at: Spot, who: Id, pos: V3) -> Option<Spot> {
        let [left, right, back, front] = thing.size();
        let (a, b, near, deep) = (-left, right, -front, back - 0.05);
        let middle = on_map(at, (a + b) / 2.0, (near + deep) / 2.0, 0.0);
        let at = Spot { z: self.floor_at(middle[0], middle[1], pos), ..at };
        let corners = [(a, near), (b, near), (a, deep), (b, deep)];
        let level = |(x, y): (f32, f32)| {
            let q = on_map(at, x, y, 0.0);
            self.p.ground([q[0], q[1], pos[2]]).is_none_or(|z| (z - at.z).abs() < LEVEL)
        };
        let clear = |from: (f32, f32, f32), to: (f32, f32, f32)| self.p.is_clear(on_map(at, from.0, from.1, from.2), on_map(at, to.0, to.1, to.2), who);
        let in_view = |up: f32| self.p.wall_between([pos[0], pos[1], at.z + up], on_map(at, (a + b) / 2.0, near, up), who).is_none();
        let from_above = |(x, y): (f32, f32)| clear((x, y, TOP), (x, y, LITTER));
        let through = |up: f32| {
            (0..5).map(|i| a + (b - a) * i as f32 / 4.0).all(|x| clear((x, near - TO_USE, up), (x, deep, up))) && [near, (near + deep) / 2.0, deep].into_iter().all(|y| clear((a, y, up), (b, y, up)))
        };
        let has_room = corners.into_iter().chain([((a + b) / 2.0, (near + deep) / 2.0)]).all(from_above) && in_view(EYES) && in_view(LOW) && through(LOW) && through(HIGH) && corners.into_iter().all(level);
        has_room.then_some(at)
    }
    /// The same, away from any wall: there is a way around it.
    fn standing(&self, g: &Gang, thing: Thing, at: Spot, who: Id, pos: V3, reach: f32) -> Option<Spot> {
        let at = Some(at).filter(|s| Self::fits(g, thing, s, pos, reach)).and_then(|s| self.with_room(thing, s, who, pos))?;
        let [left, right, back, _] = thing.size();
        let clear = |x: f32, up: f32| self.p.is_clear(on_map(at, x, back - 0.05, up), on_map(at, x, back + BEHIND, up), who);
        [-left, (right - left) / 2.0, right].into_iter().all(|x| clear(x, LOW) && clear(x, HIGH)).then_some(at)
    }
    /// With its back to the wall behind this place, if there is one and all of it fits there.
    fn settled(&self, g: &Gang, thing: Thing, at: Spot, who: Id, pos: V3, reach: f32) -> Option<Spot> {
        let fits = |s: &Spot| Self::fits(g, thing, s, pos, reach);
        Some(at).filter(fits).and_then(|s| self.flush(thing, s, who)).filter(fits).and_then(|s| self.with_room(thing, s, who, pos))
    }
    /// The walls around the player, each one once, and whether it is in sight: a place against each, right where it was seen.
    fn walls(&self, thing: Thing, who: Id, pos: V3, look: f32, far: f32) -> Vec<(Spot, bool)> {
        let from = [pos[0], pos[1], pos[2] - 1.0 + EYES];
        let mut found: Vec<(Spot, bool)> = Vec::new();
        for (way, in_sight) in around(look) {
            let (s, c) = way.sin_cos();
            let Some((hit, normal)) = self.p.wall_between(from, [from[0] - s * far, from[1] + c * far, from[2]], who) else { continue };
            let Some(new) = against(hit, normal, pos[2] - 1.0, thing) else { continue };
            let same = |w: &Spot| (w.heading - new.heading).cos() > 0.98 && to_the_back(*w, [new.x, new.y, 0.0]).abs() < SNAPS;
            if !found.iter().any(|(w, _)| same(w)) {
                found.push((new, in_sight));
            }
        }
        found
    }
    /// Where a piece begins, and if that is against a wall. One alone stays in sight as long as there is room; one of a row goes
    /// to any wall, and only stands in the open where there is none, and nothing can hang.
    fn begin(&self, g: &Gang, thing: Thing, who: Id, pos: V3, look: f32, in_row: bool) -> Option<(Spot, bool)> {
        let (reach, far) = if in_row { (ROW, ROW_WALL) } else { (REACH, WALL) };
        // Straight ahead the player would hide it.
        let look = look - TO_THE_RIGHT;
        let walls = self.walls(thing, who, pos, look, far);
        let by_wall = |seen: bool| {
            let mut of = walls.iter().filter(move |w| w.1 == seen).flat_map(|(first, _)| sideways().map(|x| first.moved(x, 0.0)));
            of.find_map(|s| self.settled(g, thing, s, who, pos, reach)).map(|s| (s, true))
        };
        let in_the_open = |seen: bool| {
            let me = Spot { x: pos[0], y: pos[1], z: pos[2] - 1.0, heading: 0.0 };
            // It faces the player, along the walls of the room if there are any.
            let along = |way: f32| walls.first().map_or(way, |(w, _)| seen_from(w.heading, way));
            let mut of = around(look).filter(|w| w.1 == seen).flat_map(|(way, _)| AHEAD.map(|y| Spot { heading: along(way), ..Spot { heading: way, ..me }.moved(0.0, y) }));
            of.find_map(|s| self.standing(g, thing, s, who, pos, reach)).map(|s| (s, false))
        };
        if in_row {
            let anywhere = || if thing.hangs() || !walls.is_empty() { None } else { in_the_open(true).or_else(|| in_the_open(false)) };
            by_wall(true).or_else(|| by_wall(false)).or_else(anywhere)
        } else {
            by_wall(true).or_else(|| in_the_open(true)).or_else(|| by_wall(false)).or_else(|| in_the_open(false))
        }
    }
    /// Along the wall to the right, from `start` on, up to where another wall comes out of it. `from` is what to look along it from.
    fn along(&self, g: &Gang, thing: Thing, from: Spot, start: Spot, who: Id, pos: V3) -> (Option<Spot>, Option<(V3, V3)>) {
        let corner = self.p.wall_between(on_map(from, 0.0, -0.5, EYES), on_map(from, 2.0 * ROW, -0.5, EYES), who);
        let ends = corner.map_or(f32::MAX, |(hit, _)| to_the_right(start, hit));
        let right = thing.size()[1];
        let spot = (0..STEPS).map(|i| i as f32 * SIDE).take_while(|x| x + right < ends)
            .find_map(|x| self.settled(g, thing, start.moved(x, 0.0), who, pos, ROW));
        (spot, corner)
    }
    /// The next piece of a row that has room. It looks for one size at each frame: a room that is full of things takes a while.
    pub(crate) fn seek(&mut self, who: Id, pos: V3) {
        let (Some(s), Some(g)) = (&self.seeking, &self.gang) else { return };
        let Some(thing) = g.unplaced().find(|t| !s.row.full.contains(&t.size())) else {
            let all_there = g.unplaced().next().is_none();
            self.close();
            if all_there {
                self.p.subtitle(t("Everything is in its place"), 4000);
            } else {
                self.p.log_line("placing: no other piece has room around the player");
                self.p.subtitle(t("No more room here. The rest goes in another part of the headquarters"), 6000);
            }
            return;
        };
        // The first one looks for the best wall.
        let found = match s.last {
            Some(last) => self.next_to(g, last, thing, who, pos),
            None => self.begin(g, thing, who, pos, self.view(who), true),
        };
        self.done("the next piece of the row");
        if let Some((spot, by_wall)) = found {
            let row = self.seeking.take().map(|s| s.row);
            self.hold(thing, spot, by_wall, row, who, pos);
        } else if let Some(s) = &mut self.seeking {
            s.row.full.push(thing.size());
        }
    }
    /// Where this one begins, after the last one.
    fn next_to(&self, g: &Gang, (before, there, by_wall): (Thing, Spot, bool), thing: Thing, who: Id, pos: V3) -> Option<(Spot, bool)> {
        let beside = before.beside(there, thing);
        if !by_wall {
            if let Some(s) = Some(beside).filter(|_| !thing.hangs()).and_then(|s| self.standing(g, thing, s, who, pos, ROW)) {
                return Some((s, false));
            }
        } else {
            let (spot, corner) = self.along(g, thing, there, beside, who, pos);
            // The next wall begins where what is on this one ends.
            let around = || {
                let (hit, normal) = corner?;
                let turned = against(hit, normal, there.z, thing)?;
                let clear = before.size()[3] + thing.size()[0] + 0.12 - 0.5;
                self.along(g, thing, turned.moved(clear, 0.0), turned.moved(clear, 0.0), who, pos).0
            };
            if let Some(s) = spot.or_else(around) {
                return Some((s, true));
            }
        }
        self.begin(g, thing, who, pos, self.view(who), true)
    }

    pub(crate) fn start_placing(&mut self, thing: Thing, all: bool, who: Id, pos: V3) {
        self.close();
        self.start_screen();
        self.done("the screen to place");
        let Some(g) = &self.gang else { return };
        if all {
            self.seeking = Some(Seek { row: Row { n: 1, total: g.unplaced().count(), full: Vec::new(), from: pos }, last: None });
            return;
        }
        // Near the old place it goes on from there. With no room anywhere it begins at the feet of the player, who takes it from
        // there.
        let look = self.view(who);
        let old = g.spot(thing).filter(|s| until(*s, pos) < REACH).map(|s| (s, false));
        let feet = || (Spot { x: pos[0], y: pos[1], z: pos[2] - 1.0, heading: look }, false);
        let (spot, by_wall) = old.or_else(|| self.begin(g, thing, who, pos, look, false)).unwrap_or_else(feet);
        self.hold(thing, spot, by_wall, None, who, pos);
        self.done("where a piece begins");
    }
    /// A piece is in the player's hand now, and in sight.
    fn hold(&mut self, thing: Thing, spot: Spot, by_wall: bool, row: Option<Row>, who: Id, pos: V3) {
        let Some(g) = &self.gang else { return };
        if let Some(Row { n, total, .. }) = row {
            self.p.subtitle(&tf!("{thing} · {n} of {total}", thing = g.name_of(thing), n = n, total = total), 6000);
        }
        let turn = self.show(thing, spot, who, pos);
        self.p.log_line(&format!("placing {thing:?} at {:.2}, {:.2}, {:.2}, rotation {:.0}, against a wall: {by_wall}, the camera turns to it: {}", spot.x, spot.y, spot.z, spot.heading.to_degrees(), turn.is_some()));
        let look = turn.map_or_else(|| self.view(who), |t| t.to.0);
        self.placing = Some(Placing { thing, spot, front: seen_from(spot.heading, look), run: (0, 0.0), row, turn });
        self.props_due = 0.0;
    }
    /// How much of a move the piece makes before a wall stops it. Back to the player it always comes.
    fn free_way(&self, thing: Thing, at: Spot, by: [f32; 2], who: Id, pos: V3) -> f32 {
        let far = by[0].hypot(by[1]);
        if far == 0.0 || until(Spot { x: at.x + by[0], y: at.y + by[1], ..at }, pos) < until(at, pos) {
            return 1.0;
        }
        let [left, right, back, front] = thing.size();
        let [x, y] = [by[0] / far, by[1] / far];
        // Half of the piece along the move, and across it.
        let (s, c) = at.heading.sin_cos();
        let (wide, deep) = ((left + right) / 2.0, (back + front) / 2.0);
        let half = |x: f32, y: f32| wide * (x * c + y * s).abs() + deep * (y * c - x * s).abs();
        let (along, across) = (half(x, y), (half(-y, x) - FLAT).max(0.0));
        let middle = on_map(at, (right - left) / 2.0, (back - front) / 2.0, EYES);
        let room = [-across, 0.0, across].into_iter().filter_map(|k| {
            let from = [middle[0] - y * k, middle[1] + x * k, middle[2]];
            let reach = along + far + AIR;
            let (hit, _) = self.p.wall_between(from, [from[0] + x * reach, from[1] + y * reach, from[2]], who)?;
            Some((hit[0] - from[0]) * x + (hit[1] - from[1]) * y - along - AIR)
        });
        room.fold(far, f32::min).max(0.0) / far
    }

    pub(crate) fn nudge(&mut self, a: [bool; COUNT], who: Id, pos: V3) {
        self.turn_the_camera(who);
        let area = self.gang.as_ref().and_then(turf::of_hq);
        let on = |t: Key| a[t as usize] as i32 as f32;
        let (side, long) = (on(Key::Right) - on(Key::Left), on(Key::Up) - on(Key::Down));
        let moves = side != 0.0 || long != 0.0;
        // Up is always away from who looks, also after they turned the camera; it does not change with the key held.
        let look = self.placing.as_ref().filter(|m| moves && self.now - m.run.1 >= SLOW_AGAIN).map(|m| m.turn.map_or_else(|| self.view(who), |t| t.to.0));
        let Some(m) = &mut self.placing else { return };
        if let Some(look) = look {
            m.front = seen_from(m.front, look);
        }
        let (s, c) = m.front.sin_cos();
        if moves {
            m.run = (if self.now - m.run.1 < SLOW_AGAIN { m.run.0.saturating_add(1) } else { 0 }, self.now);
        }
        let step = 0.1 * (1.0 + m.run.0 as f32 / 6.0).min(3.0);
        // One way and then the other: at a wall it goes on along it.
        let (thing, mut to) = (m.thing, m.spot);
        for by in [[side * step * c, side * step * s], [-long * step * s, long * step * c]] {
            let k = self.free_way(thing, to, by, who, pos);
            (to.x, to.y) = (to.x + by[0] * k, to.y + by[1] * k);
        }
        let Some(m) = &mut self.placing else { return };
        let (x, y) = (to.x, to.y);
        // It goes up and down with the floor, and keeps the height the player chose over it.
        let floor = |x: f32, y: f32| self.p.ground([x, y, m.spot.z + STEP]);
        let slope = if moves { floor(x, y).zip(floor(m.spot.x, m.spot.y)).map_or(0.0, |(a, b)| a - b) } else { 0.0 };
        let new = Spot {
            x,
            y,
            z: m.spot.z + 0.02 * (on(Key::TabRight) - on(Key::TabLeft)) + if slope.abs() < STEP { slope } else { 0.0 },
            heading: (m.spot.heading + 5f32.to_radians() * (on(Key::Alt) - on(Key::Extra))).rem_euclid(TAU),
        };
        // It does not leave the ground of the headquarters.
        let edge = |s: Spot| area.map_or(0.0, |a| a.edge([s.x, s.y, s.z]));
        let stays = edge(new) <= 0.0 || edge(new) < edge(m.spot);
        if stays && (until(new, pos) <= m.reach() || until(new, pos) < until(m.spot, pos)) {
            m.spot = new;
        }
        self.props_due = 0.0;
        let (thing, spot, cancel) = (m.thing, m.spot, m.reach() + BEYOND);
        if a[Key::Accept as usize] {
            if !area.is_some_and(|a| a.holds([spot.x, spot.y, spot.z])) {
                self.p.subtitle(t("Only inside the headquarters' territory"), 3000);
                return;
            }
            self.put_it_here(who, pos);
        } else if a[Key::Back as usize] || until(spot, pos) > cancel {
            self.p.log_line(&format!("{thing:?}: placing canceled"));
            self.close();
        }
    }
    /// The piece stays, against the wall if it was almost there, and the next one of the row comes to the hand.
    fn put_it_here(&mut self, who: Id, pos: V3) {
        let Some(m) = &self.placing else { return };
        let thing = m.thing;
        let snapped = self.flush(thing, m.spot, who).filter(|s| thing.hangs() || (s.x - m.spot.x).hypot(s.y - m.spot.y) < SNAPS);
        if thing.hangs() && snapped.is_none() {
            self.p.subtitle(t("This one hangs on a wall. Put it against one"), 3000);
            return;
        }
        let spot = snapped.unwrap_or(m.spot);
        self.p.log_line(&format!("{thing:?} placed at {:.2}, {:.2}, {:.2}, rotation {:.0}, against a wall: {}", spot.x, spot.y, spot.z, spot.heading.to_degrees(), snapped.is_some()));
        let Some(g) = &mut self.gang else { return };
        g.put(thing, Some(spot));
        self.save_at = 0.0;
        self.props_due = 0.0;
        let Some(mut row) = self.placing.as_mut().and_then(|m| m.row.take()) else {
            self.close();
            return;
        };
        self.placing = None;
        // Next to a piece away from the walls there may be room that was not looked at.
        if distance(row.from, pos) > MOVED || snapped.is_none() {
            (row.from, row.full) = (pos, Vec::new());
        }
        row.n += 1;
        self.seeking = Some(Seek { row, last: Some((thing, spot, snapped.is_some())) });
        self.seek(who, pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn the_back_goes_to_the_wall_and_the_arrows_along_it() {
        // A wall to the north, and one to the east, seen from inside.
        let north = against([5.0, 10.0, 1.2], [0.0, -1.0, 0.0], 3.0, Thing::Safe).unwrap();
        assert!((north.heading, north.x, north.z) == (0.0, 5.0, 3.0) && (north.y - (10.0 - 0.296 - AIR)).abs() < 1e-4, "{north:?}");
        let east = against([10.0, 5.0, 1.2], [-1.0, 0.0, 0.0], 3.0, Thing::Keys).unwrap();
        assert!((east.heading + FRAC_PI_2).abs() < 1e-5 && (east.x - (10.0 - AIR)).abs() < 1e-4, "{east:?}");
        // To the right of who faces the east wall is the south.
        assert!(on_map(east, 1.0, 0.0, 0.0)[1] < 4.01);
        assert!((to_the_right(east, [10.0, 2.0, 0.0]) - 3.0).abs() < 1e-4 && (to_the_back(east, [10.0, 2.0, 0.0]) - AIR).abs() < 1e-4);
        assert_eq!(against([0.0; 3], [0.0, 0.0, 1.0], 0.0, Thing::Safe), None, "a floor");
        // Up is away from the player, whatever way the piece is turned.
        for (heading, look) in [(0.0, 0.3), (FRAC_PI_2, 0.3), (PI, -0.5), (-FRAC_PI_2, 2.9), (0.2, 6.1)] {
            let turn = (seen_from(heading, look) - look).rem_euclid(TAU);
            assert!(turn.min(TAU - turn) <= FRAC_PI_2 / 2.0 + 1e-4, "{heading} {look}");
        }
    }
}
