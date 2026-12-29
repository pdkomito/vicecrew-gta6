//! The vehicles of the gang. What the mod puts in the game cannot be taken out of it: so each one is looked for around
//! its place before another is made, and nothing ever deletes one.

use crate::bridge::{mm3_64, Bridge, Id, V3};
use crate::prompts::distance;
use crate::props::{on_map, until};
use crate::world::Kind;
use vicecrew_core::data::RIDES;
use vicecrew_core::gang::{Owned, Spot};
use vicecrew_core::menu::DELIVERED;

/// Meters from where a vehicle is looked for and, if it is not there, made.
const COMES: f32 = 90.0;
/// How far from its place one still counts as the same.
const AROUND: f32 = 9.0;
/// Two vehicles closer than this are one inside the other.
const WRECK: f32 = 3.4;
const LOADS: f64 = 10.0;
const SHOWS: f64 = 6.0;
/// A sold vehicle that did not get out by itself in this time goes to a street far away, once nobody is looking: many
/// yards are closed by a gate, and a vehicle cannot be deleted.
const STUCK: f64 = 25.0;
const FAR_STREET: f32 = 300.0;
/// Meters from the player from which the sale is over.
const GONE: f32 = 150.0;
/// How many times each one can be made in one session of the game.
const TIMES: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Looking,
    Loading(f64, V3),
    Asked(f64),
    Here(Id),
    /// The game refused it, or it was already made too many times.
    Out,
}

#[derive(Clone, Debug)]
struct Car {
    ride: u8,
    spot: Spot,
    stage: Stage,
    made: u8,
}

/// Someone of the gang takes a vehicle that was sold.
struct Sale {
    car: Id,
    driver: Id,
    since: f64,
    at_the_wheel: bool,
}

#[derive(Default)]
pub struct Cars {
    list: Vec<Car>,
    sale: Option<Sale>,
    look_at: f64,
    turn: usize,
}

/// Where it can be made: its place or, with a wreck there, next to it. What is left of a vehicle stays in the game, and
/// another made inside it would blow up too. Empty when there is no free floor.
fn room_for(p: &Bridge, spot: Spot) -> Option<V3> {
    let at = [spot.x, spot.y, spot.z];
    let wrecks: Vec<V3> = p.everything(Kind::Vehicle, at, 14.0).into_iter().filter(|h| p.is_dead(*h)).filter_map(|h| p.pos(h)).collect();
    if wrecks.iter().all(|w| distance(*w, at) > WRECK) {
        return Some(at);
    }
    let floor = p.ground(at);
    [(3.6, 0.0), (-3.6, 0.0), (0.0, 6.5), (0.0, -6.5), (3.6, 6.5), (-3.6, 6.5)].map(|(x, y)| on_map(spot, x, y, 0.0)).into_iter().find(|q| {
        let flat = match (p.ground(*q), floor) {
            (Some(a), Some(b)) => (a - b).abs() < 0.5,
            _ => false,
        };
        flat && wrecks.iter().all(|w| distance(*w, *q) > WRECK)
    })
}

/// Nothing where a vehicle would be delivered, and floor at the height of the player's. One made inside a wall blows up.
pub fn has_room_ahead(p: &Bridge, player: Id, pos: V3, heading: f32) -> bool {
    /// Half the length and half the width of what is delivered, and the height of the look over the feet of the player.
    const HALF: (f32, f32) = (2.6, 1.0);
    const LOW: f32 = 0.3;
    let (s, c) = heading.sin_cos();
    let at = |ahead: f32, side: f32| [pos[0] - s * ahead + c * side, pos[1] + c * ahead + s * side, pos[2] - LOW];
    let (near, far) = (DELIVERED - HALF.0, DELIVERED + HALF.0);
    let floor = p.ground(at(DELIVERED, 0.0)).is_some_and(|z| (z - (pos[2] - 1.0)).abs() < 1.2);
    let me = at(0.0, 0.0);
    let looks = [(me, at(far, 0.0)), (me, at(near, HALF.1)), (me, at(near, -HALF.1)), (at(near, HALF.1), at(far, HALF.1)), (at(near, -HALF.1), at(far, -HALF.1)), (at(far, HALF.1), at(far, -HALF.1))];
    let mine = if p.in_vehicle(player) { p.vehicle_of(player).unwrap_or(player) } else { player };
    floor && !looks.into_iter().any(|(from, to)| p.is_blocked(from, to, mine))
}

/// A street far from the player, on whichever side there is one.
fn far_street(p: &Bridge, player: V3) -> Option<(V3, f32)> {
    (0..8).find_map(|i| {
        let (y, x) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        p.street_near([player[0] + x * FAR_STREET, player[1] + y * FAR_STREET, player[2]]).filter(|(q, _)| distance(*q, player) > GONE)
    })
}

fn model(ride: u8) -> u64 {
    mm3_64(RIDES[ride as usize % RIDES.len()].model)
}

impl Cars {
    pub fn forget(&mut self) {
        *self = Self::default();
    }
    pub fn here(&self) -> usize {
        self.list.iter().filter(|c| matches!(c.stage, Stage::Here(_))).count()
    }

    /// Keeps the list equal to what the gang has, without losing what is already in the game.
    fn sync(&mut self, rides: &[Owned]) {
        let mut old = std::mem::take(&mut self.list);
        for o in rides {
            let Some(spot) = o.spot else { continue };
            let same = old.iter().position(|c| c.ride == o.ride && c.spot == spot).or_else(|| old.iter().position(|c| {
                c.ride == o.ride && !rides.iter().any(|r| r.ride == c.ride && r.spot == Some(c.spot))
            }));
            let car = same.map(|i| old.swap_remove(i));
            self.list.push(car.map_or(Car { ride: o.ride, spot, stage: Stage::Looking, made: 0 }, |c| {
                // At a new place it gets another chance.
                let stage = if c.stage == Stage::Out && c.spot != spot && c.made < TIMES { Stage::Looking } else { c.stage };
                Car { spot, stage, ..c }
            }));
        }
    }

    /// The vehicle at this place of the gang's list, if it is in the game.
    fn of(&self, o: &Owned) -> Option<Id> {
        self.list.iter().find_map(|c| match c.stage {
            Stage::Here(h) if c.ride == o.ride && Some(c.spot) == o.spot => Some(h),
            _ => None,
        })
    }

    /// Which of the gang's vehicles the player is driving.
    pub fn driven_by(&self, p: &Bridge, player: Id, rides: &[Owned]) -> Option<u8> {
        if !p.in_vehicle(player) {
            return None;
        }
        rides.iter().position(|o| self.of(o).is_some_and(|h| p.exists(h) && p.driver(h) == Some(player))).map(|i| i as u8)
    }

    /// A little at each turn of 0.25 s: one vehicle.
    pub fn tend(&mut self, p: &Bridge, now: f64, rides: &[Owned], player: V3) {
        self.tend_sale(p, now, player);
        if now < self.look_at {
            return;
        }
        self.look_at = now + 0.25;
        self.sync(rides);
        if self.list.is_empty() {
            return;
        }
        // One that is on its way goes first: two at the same time would get mixed up.
        self.turn = (self.turn + 1) % self.list.len();
        let i = self.list.iter().position(|c| matches!(c.stage, Stage::Loading(..) | Stage::Asked(..))).unwrap_or(self.turn);
        let taken: Vec<Id> = self.list.iter().filter_map(|c| if let Stage::Here(h) = c.stage { Some(h) } else { None }).chain(self.sale.iter().map(|s| s.car)).collect();
        let c = &mut self.list[i];
        let (model, spot) = (model(c.ride), [c.spot.x, c.spot.y, c.spot.z]);
        // The wreck of the last one is still there, and is not it.
        let find = |radius: f32| p.around(Kind::Vehicle, model, spot, radius).into_iter().find(|h| !taken.contains(h) && !p.is_dead(*h));
        match c.stage {
            Stage::Here(h) => {
                if !p.exists(h) || p.is_dead(h) {
                    // Destroyed or taken away: another one is delivered at the same place.
                    c.stage = Stage::Looking;
                }
            }
            Stage::Looking if until(c.spot, player) < COMES => {
                if let Some(h) = find(AROUND) {
                    p.make_legal(h);
                    p.log_line(&format!("{} was already at its place", RIDES[c.ride as usize].name));
                    c.stage = Stage::Here(h);
                } else if c.made >= TIMES {
                    c.stage = Stage::Out;
                    p.log_line(&format!("{} was already made {TIMES} times in this session: no more", RIDES[c.ride as usize].name));
                } else if let Some(at) = room_for(p, c.spot) {
                    p.load_model(model);
                    c.stage = Stage::Loading(now, at);
                } else {
                    self.look_at = now + 3.0;
                    p.log_once(0x921, "no room for the vehicle: wrecks all around its place");
                }
            }
            Stage::Loading(since, at) => {
                if p.load_model(model) {
                    c.made += 1;
                    let ok = p.create_vehicle(model, [at[0], at[1], at[2] + 0.3], c.spot.heading);
                    c.stage = if ok { Stage::Asked(now) } else { Stage::Out };
                    if !ok {
                        p.log_line(&format!("the game refused to make {}", RIDES[c.ride as usize].name));
                    }
                } else if now - since > LOADS {
                    p.log_line(&format!("the model of {} did not load", RIDES[c.ride as usize].name));
                    c.stage = Stage::Out;
                }
            }
            Stage::Asked(since) => {
                if let Some(h) = find(AROUND) {
                    p.settle_vehicle(h);
                    p.stop_model(model);
                    p.log_line(&format!("{} delivered in {:.1} s", RIDES[c.ride as usize].name, now - since));
                    c.stage = Stage::Here(h);
                } else if now - since > SHOWS {
                    p.stop_model(model);
                    p.log_line(&format!("{} did not show up", RIDES[c.ride as usize].name));
                    c.stage = Stage::Looking;
                }
            }
            _ => {}
        }
    }

    /// The gang sold this one: `driver` takes it away. False if there is no vehicle or nobody to drive it.
    pub fn sell(&mut self, p: &Bridge, now: f64, o: &Owned, driver: Option<Id>) -> bool {
        let car = self.of(o);
        self.list.retain(|c| !(c.ride == o.ride && Some(c.spot) == o.spot));
        let (Some(car), Some(driver)) = (car.filter(|h| p.exists(*h)), driver) else { return false };
        if p.driver(car).is_some() || self.sale.is_some() {
            return false;
        }
        p.stop_following(driver);
        p.get_up(driver);
        // On foot: told to get there by any means, they would take another one on the way.
        p.run_to(driver, car, 2.0);
        self.sale = Some(Sale { car, driver, since: now, at_the_wheel: false });
        true
    }
    pub fn seller(&self) -> Option<Id> {
        self.sale.as_ref().map(|s| s.driver)
    }

    fn tend_sale(&mut self, p: &Bridge, now: f64, player: V3) {
        let Some(s) = &mut self.sale else { return };
        if !p.exists(s.driver) || !p.exists(s.car) || p.is_down(s.driver) {
            self.sale = None;
            return;
        }
        let (Some(a), Some(b)) = (p.pos(s.driver), p.pos(s.car)) else { return };
        if !s.at_the_wheel {
            if distance(a, b) < 5.0 || now - s.since > 20.0 {
                p.put_at_the_wheel(s.driver, s.car);
                p.drive_away(s.driver, s.car, 14.0);
                (s.at_the_wheel, s.since) = (true, now);
            }
            return;
        }
        let (elapsed, away) = (now - s.since, distance(b, player));
        if elapsed > STUCK && p.driver(s.car) != Some(s.driver) {
            // Someone else took the wheel, or whoever was driving got out.
            self.sale = None;
            return;
        }
        if away <= GONE && elapsed > STUCK && !p.in_view(b, 5.0) {
            if let Some((q, way)) = far_street(p, player) {
                p.set_position(s.car, [q[0], q[1], q[2] + 0.6]);
                p.set_heading(s.car, way);
                p.drive_away(s.driver, s.car, 14.0);
                p.log_line(&format!("sold vehicle did not find the way out: moved to a street {:.0} m away", distance(q, player)));
                self.sale = None;
                return;
            }
        }
        // While the player watches it stuck, it waits a little longer.
        if away > GONE || elapsed > 6.0 * STUCK {
            p.log_once(0x920, &format!("sold vehicle {away:.0} m away after {elapsed:.0} s"));
            // The driver is of the cast, which takes care of them from here on.
            self.sale = None;
        }
    }
}
