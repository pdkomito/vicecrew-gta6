//! How someone of the gang goes with the player. The walking is of the game's own group; here is what it does not do:
//! getting up from a gesture, catching up from far away, and getting in and out of the vehicle. They come on foot or in the
//! vehicle of the player: the game would have them take the first bus of the street. Only who has no seat in it takes
//! another one, parked around there, and drives after the player.

use crate::bridge::{Bridge, Id, V3};
use crate::cast::Actor;
use crate::crew::Player;
use crate::prompts::distance;

/// Meters within which they are with the player, and next to them.
const CLOSE: f32 = 12.0;
const BESIDE: f32 = 6.0;
/// Farther than this they do not wait to see whether the group brings them.
const FAR: f32 = 30.0;
/// The vehicle is only worth going to within these meters.
pub const TO_VEHICLE: f32 = 40.0;
/// Seconds in the same place until something else is tried, and until they count as stuck.
const STILL: f64 = 3.0;
const STUCK: f64 = 8.0;
/// Farther than this, coming for this long without getting closer by a step is going around in circles.
const ASTRAY: f32 = 60.0;
const CIRCLES: f64 = 15.0;
/// Seconds the end of a gesture can take before it is cut, and before it does not matter anymore.
const RISES: f64 = 1.5;
const RISEN: f64 = 3.0;
/// Seconds to get in the vehicle, and out of it, before being told again.
const BOARDS: f64 = 12.0;
const LEAVES: f64 = 4.0;
/// This close to the vehicle they look at which side of it they are on.
const AT_IT: f32 = 7.0;
/// Seconds somebody else can be in their seat: the ones who get in through the other door only pass by it.
const PASSES: f64 = 2.5;
/// Times the group can leave someone behind before they go by their own task for good.
const SLIPS: u32 = 3;
/// Farther than this they sprint.
const SPRINT: f32 = 30.0;
/// Seconds to take a step aside, and how far the player goes until whoever did it comes along again.
const STEPS: f64 = 5.0;
const GOES_ON: f32 = 2.5;
/// Seconds whoever is at the wheel of another vehicle waits for the ones still on the way to it.
const WAITS: f64 = 12.0;
/// The player is on foot: this close, and stopped for this long, they leave the other vehicle too.
const ARRIVES: f32 = 25.0;
const PARKS: f64 = 1.5;
/// Seconds stopped far from the player until the order to drive after them goes out again.
const TELLS: f64 = 6.0;

/// Another vehicle, for who has no seat in the player's, and the seat in it: -1 is the wheel.
pub type Lift = (Id, i32);

/// What there is for them at this moment.
#[derive(Clone, Copy, Default)]
pub struct Offer {
    /// The seat in the vehicle the player is in, when it can be reached.
    pub seat: Option<i32>,
    /// Where to go when they are on top of the player.
    pub room: Option<V3>,
    pub lift: Option<Lift>,
    /// Somebody is still on the way to the vehicle they are at the wheel of.
    pub awaited: bool,
}

/// The way to a seat.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Door {
    /// Still far from the vehicle.
    Far,
    /// It is on the other side: goes around the vehicle, to here.
    Around(V3),
    /// In front of it, and told to get in.
    There,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// Leaving the gesture they were in.
    Rising { since: f64, cut: bool },
    /// Running to where the player is, always on foot: around what is in the way or, when that does not work, straight.
    Coming { told: f64, straight: bool },
    /// In the game's own group.
    Together { checked: f64 },
    /// Too close to the player, who stopped here: goes over there, and stays until the player goes on.
    Aside { to: V3, from: V3, told: f64, there: bool },
    Boarding { car: Id, seat: i32, told: f64, tries: u32, door: Door },
    Riding { car: Id, seat: i32 },
    /// On the way to another vehicle, and in it: `after` is the one it was told to go after.
    Fetching { car: Id, seat: i32, told: f64, tries: u32, door: Door },
    Trailing { car: Id, seat: i32, after: Option<Id>, told: f64 },
    Leaving { car: Id, told: f64 },
}

impl Stage {
    fn call(&self) -> &'static str {
        match self {
            Stage::Rising { cut: false, .. } => "leaves the gesture",
            Stage::Rising { cut: true, .. } => "is still in the gesture: cut",
            Stage::Coming { straight: false, .. } => "comes running",
            Stage::Coming { straight: true, .. } => "found no way around: comes straight",
            Stage::Together { .. } => "goes in the group",
            Stage::Aside { .. } => "gives the player room",
            Stage::Boarding { .. } => "goes to the vehicle",
            Stage::Riding { .. } => "is in the vehicle",
            Stage::Fetching { .. } => "has no seat and goes to another vehicle",
            Stage::Trailing { .. } => "is in another vehicle",
            Stage::Leaving { .. } => "gets out of the vehicle",
        }
    }
}

pub struct Follower {
    stage: Stage,
    /// The last place they were in, and since when.
    still: (V3, f64),
    /// The closest they got to the player while coming, and when.
    closest: (f32, f64),
    slips: u32,
    /// Since when somebody else is in the seat they are going to.
    taken: Option<f64>,
    /// The seats of the vehicle of the player they could not get to: against a wall, for instance.
    shut: Vec<Lift>,
}

impl Follower {
    /// Whatever they were doing ends here.
    pub fn new(p: &Bridge, now: f64, a: Actor) -> Self {
        p.get_up(a.h);
        Follower { stage: Stage::Rising { since: now, cut: false }, still: (a.pos, now), closest: (f32::MAX, now), slips: 0, taken: None, shut: Vec::new() }
    }

    /// The seat of this vehicle they are in, or going to.
    pub fn seat_in(&self, vehicle: Id) -> Option<i32> {
        match self.stage {
            Stage::Boarding { car, seat, .. } | Stage::Riding { car, seat } if car == vehicle && seat >= 0 => Some(seat),
            _ => None,
        }
    }
    /// The other vehicle they are in, or going to.
    pub fn lift(&self) -> Option<Lift> {
        match self.stage {
            Stage::Fetching { car, seat, .. } | Stage::Trailing { car, seat, .. } => Some((car, seat)),
            _ => None,
        }
    }
    /// The seats of this vehicle they could not get to.
    pub fn shut_out(&self, vehicle: Id) -> Vec<i32> {
        self.shut.iter().filter(|l| l.0 == vehicle).map(|l| l.1).collect()
    }
    pub fn is_going_to(&self, vehicle: Id) -> bool {
        matches!(self.stage, Stage::Fetching { car, .. } if car == vehicle)
    }
    pub fn is_trailing(&self) -> bool {
        matches!(self.stage, Stage::Trailing { .. })
    }
    /// Done with the gesture of before.
    pub fn is_up(&self) -> bool {
        !matches!(self.stage, Stage::Rising { .. })
    }
    pub fn is_together(&self) -> bool {
        matches!(self.stage, Stage::Together { .. })
    }
    /// Where they are going to stay, when they give the player room.
    pub fn stays_at(&self) -> Option<V3> {
        if let Stage::Aside { to, .. } = self.stage { Some(to) } else { None }
    }
    pub fn is_riding(&self) -> bool {
        matches!(self.stage, Stage::Riding { .. } | Stage::Trailing { .. })
    }
    /// Cannot get to the player from where they are, `away` meters from them.
    pub fn is_stuck(&self, now: f64, away: f32) -> bool {
        let circles = away > ASTRAY && now - self.closest.1 > CIRCLES;
        away > CLOSE && matches!(self.stage, Stage::Coming { .. }) && (now - self.still.1 > STUCK || circles)
    }
    /// They were put in another place: from there they come.
    pub fn moved(&mut self, p: &Bridge, now: f64, h: Id, to: V3, player: &Player) {
        (self.stage, self.still, self.closest) = (Stage::Coming { told: now, straight: false }, (to, now), (f32::MAX, now));
        p.run_to(h, player.h, 2.0);
    }

    /// Every 0.25 s. What changed, for the log.
    pub fn step(&mut self, p: &Bridge, now: f64, a: Actor, player: &Player, offer: Offer) -> Option<String> {
        if distance(a.pos, self.still.0) > 0.6 {
            self.still = (a.pos, now);
        }
        let away = distance(a.pos, player.pos);
        if away < self.closest.0 - 5.0 || !matches!(self.stage, Stage::Coming { .. }) {
            self.closest = (away, now);
        }
        if player.car.is_none() {
            self.shut.clear();
        }
        let next = self.next(p, now, a, player, offer, away)?;
        let was = std::mem::replace(&mut self.stage, next);
        self.taken = None;
        let still_coming = matches!((was, next), (Stage::Coming { .. }, Stage::Coming { .. }));
        if !still_coming {
            // The time in the same place only goes on while one way of coming takes the place of the other.
            self.still = (a.pos, now);
        }
        if player.car.is_some() && matches!(next, Stage::Coming { .. } | Stage::Fetching { .. }) {
            // The group of the game puts everyone in the vehicle of its leader: with no seat left, in the place of another.
            p.stop_following(a.h);
        } else if matches!((was, next), (Stage::Together { .. }, Stage::Coming { .. })) {
            self.slips += 1;
        }
        let pace = if away > SPRINT { 3.0 } else { 2.0 };
        let mut line = format!("{}, {away:.0} m from the player", next.call());
        match next {
            Stage::Rising { .. } => p.stop_now(a.h),
            Stage::Coming { straight: false, .. } => p.run_to(a.h, player.h, pace),
            Stage::Coming { straight: true, .. } => p.run_straight(a.h, player.pos, pace),
            Stage::Together { .. } => {
                p.stop_task(a.h);
                let is_in = p.join_player(a.h, player.h);
                line += &format!("; the game says {is_in}");
            }
            Stage::Aside { to, .. } => p.go_to(a.h, to, 1.0),
            Stage::Boarding { car, seat, told, tries, .. } => {
                let door = tell_to_get_in(p, a, (car, seat), true);
                self.stage = Stage::Boarding { car, seat, told, tries, door };
                line += &format!(", seat {seat}");
            }
            Stage::Fetching { car, seat, told, tries, .. } => {
                let door = tell_to_get_in(p, a, (car, seat), false);
                self.stage = Stage::Fetching { car, seat, told, tries, door };
                line += &format!(", seat {seat}");
            }
            Stage::Riding { .. } | Stage::Trailing { .. } => {}
            Stage::Leaving { car, .. } => p.leave_vehicle(a.h, car),
        }
        // Next to the player, taking a step to stay there is not news.
        let step = [was, next].iter().any(|s| matches!(s, Stage::Aside { .. })) && away < CLOSE;
        (!step && (!still_coming || away > CLOSE)).then_some(line)
    }

    /// Somebody else is in the seat they are going to, and not just passing by it.
    fn lost_the_seat(&mut self, p: &Bridge, now: f64, a: Actor, (car, seat): Lift) -> bool {
        let other = p.who_sits(car, seat).is_some_and(|h| h != a.h);
        self.taken = other.then(|| self.taken.unwrap_or(now));
        self.taken.is_some_and(|since| now - since > PASSES)
    }

    /// The next step of the way to a seat.
    fn on_the_way(&mut self, p: &Bridge, now: f64, a: Actor, lift: Lift, door: Door, of_player: bool) -> Door {
        let next = match door {
            Door::Far => side_of(p, a, lift),
            Door::Around(to) => match p.other_side(a.pos, lift.0, lift.1) {
                Some(q) if now - self.still.1 < STILL => Door::Around(if distance(q, to) > 1.0 { q } else { to }),
                // Around it, or as far as it goes.
                _ => Door::There,
            },
            Door::There => door,
        };
        if next != door {
            match next {
                Door::Around(to) => p.go_to(a.h, to, 2.0),
                Door::There if door != Door::Far => p.get_in(a.h, lift.0, lift.1, of_player),
                _ => {}
            }
            self.still = (a.pos, now);
        }
        next
    }

    /// What comes after what they are doing now, if it is over.
    fn next(&mut self, p: &Bridge, now: f64, a: Actor, player: &Player, offer: Offer, away: f32) -> Option<Stage> {
        let idle = now - self.still.1;
        let board = player.car.zip(offer.seat).filter(|_| away < TO_VEHICLE)
            .map(|(car, seat)| Stage::Boarding { car, seat, told: now, tries: 0, door: Door::Far })
            .or(player.car.and(offer.lift).map(|(car, seat)| Stage::Fetching { car, seat, told: now, tries: 0, door: Door::Far }));
        let riding = |car: Id| Stage::Riding { car, seat: p.seat_of(a.h, car) };
        // The group kept leaving them behind: they stay on their own.
        let alone = self.slips >= SLIPS;
        let coming = Stage::Coming { told: now, straight: false };
        let joins = away < CLOSE && !alone && player.car.is_none();
        let on_foot = board.unwrap_or(if joins { Stage::Together { checked: now } } else { coming });
        if matches!(self.stage, Stage::Coming { .. } | Stage::Together { .. } | Stage::Aside { .. }) {
            // Whoever goes with the player is only ever in the vehicle of the player.
            match p.vehicle_of(a.h) {
                Some(car) if player.car == Some(car) => return Some(riding(car)),
                Some(car) => return Some(Stage::Leaving { car, told: now }),
                None => {}
            }
        }
        match self.stage {
            Stage::Rising { since, cut } => {
                let lasts = now - since;
                if lasts < 0.2 {
                    return None;
                }
                if lasts < RISEN && p.in_gesture(a.h) {
                    return (lasts > RISES && !cut).then_some(Stage::Rising { since, cut: true });
                }
                Some(match p.vehicle_of(a.h) {
                    Some(car) if player.car == Some(car) => riding(car),
                    Some(car) => Stage::Leaving { car, told: now },
                    None => on_foot,
                })
            }
            Stage::Coming { told, straight } => {
                if board.is_some() || joins {
                    return Some(on_foot);
                }
                if away < BESIDE {
                    return None;
                }
                let tried = now - told > STILL;
                // The straight way goes to where the player was: it does not last.
                if tried && (straight || idle > STILL) {
                    return Some(Stage::Coming { told: now, straight: !straight });
                }
                // The player walked away from who had already arrived.
                (away < CLOSE && idle > 1.0 && now - told > 1.0).then_some(coming)
            }
            Stage::Together { checked } => {
                if board.is_some() {
                    return board;
                }
                if player.car.is_some() || away > FAR || away > CLOSE && idle > STILL {
                    return Some(coming);
                }
                if let Some(to) = offer.room {
                    return Some(Stage::Aside { to, from: player.pos, told: now, there: false });
                }
                if now - checked > 1.0 {
                    self.stage = Stage::Together { checked: now };
                    if !p.is_with(a.h, player.h) && !p.join_player(a.h, player.h) {
                        // The game does not take them in the group at all: no use trying it again and again.
                        self.slips = SLIPS;
                        return Some(coming);
                    }
                }
                None
            }
            Stage::Aside { to, from, told, there } => {
                if board.is_some() || away > CLOSE || distance(player.pos, from) > GOES_ON {
                    return Some(on_foot);
                }
                if !there && (distance(a.pos, to) < 0.6 || now - told > STEPS) {
                    // The group of the game would bring them back.
                    p.stand(a.h);
                    self.stage = Stage::Aside { to, from, told, there: true };
                }
                None
            }
            Stage::Boarding { car, seat, told, tries, door } => {
                let inside = p.vehicle_of(a.h);
                if inside == Some(car) && player.car == Some(car) {
                    return Some(Stage::Riding { car, seat });
                }
                if player.car != Some(car) {
                    return Some(inside.map_or(on_foot, |car| Stage::Leaving { car, told: now }));
                }
                // Somebody else sat there first: there may be another seat, or another vehicle.
                if away > TO_VEHICLE || self.lost_the_seat(p, now, a, (car, seat)) {
                    return Some(coming);
                }
                // Standing in front of the wrong door: from there they do not get in.
                let stands = door == Door::There && idle > STILL && p.other_side(a.pos, car, seat).is_some();
                if now - told > BOARDS || stands {
                    let mut to = door;
                    if tries >= 1 && !p.in_view(a.pos, 1.0) && p.is_seat_free(car, seat) {
                        p.put_in_seat(a.h, car, seat);
                    } else if tries >= 1 && door != Door::Far {
                        self.shut.push((car, seat));
                        return Some(coming);
                    } else {
                        to = tell_to_get_in(p, a, (car, seat), true);
                        self.still = (a.pos, now);
                    }
                    self.stage = Stage::Boarding { car, seat, told: now, tries: tries + 1, door: to };
                    return None;
                }
                let door = self.on_the_way(p, now, a, (car, seat), door, true);
                self.stage = Stage::Boarding { car, seat, told, tries, door };
                None
            }
            Stage::Riding { car, .. } => {
                if p.vehicle_of(a.h) != Some(car) {
                    return Some(on_foot);
                }
                (player.car != Some(car)).then_some(Stage::Leaving { car, told: now })
            }
            Stage::Fetching { car, seat, told, tries, door } => {
                match p.vehicle_of(a.h) {
                    Some(inside) if inside == car => return Some(Stage::Trailing { car, seat, after: None, told: now }),
                    Some(inside) => return Some(Stage::Leaving { car: inside, told: now }),
                    None => {}
                }
                let late = now - told > BOARDS;
                let gone = p.is_dead(car) || self.lost_the_seat(p, now, a, (car, seat)) || p.pos(car).is_none_or(|q| distance(q, a.pos) > TO_VEHICLE);
                if player.car.is_none() || gone || late && tries >= 1 {
                    return Some(coming);
                }
                self.stage = if late {
                    Stage::Fetching { car, seat, told: now, tries: tries + 1, door: tell_to_get_in(p, a, (car, seat), false) }
                } else {
                    Stage::Fetching { car, seat, told, tries, door: self.on_the_way(p, now, a, (car, seat), door, false) }
                };
                None
            }
            Stage::Trailing { car, seat, after, told } => {
                if p.vehicle_of(a.h) != Some(car) {
                    return Some(coming);
                }
                if player.car == Some(car) {
                    return Some(riding(car));
                }
                let at_the_wheel = seat < 0;
                let over = match player.car {
                    // As far as it goes: the rest is on foot.
                    None => away < CLOSE || away < ARRIVES && idle > PARKS || idle > TELLS,
                    Some(_) => p.is_dead(car) || !at_the_wheel && now - told > WAITS && p.driver(car).is_none(),
                };
                if over {
                    return Some(Stage::Leaving { car, told: now });
                }
                let to = player.car.filter(|_| at_the_wheel)?;
                let starts = after != Some(to) && (after.is_some() || !offer.awaited || now - told > WAITS);
                let stopped = after.is_some() && away > ARRIVES && idle > TELLS && now - told > TELLS;
                if (starts || stopped) && p.goes_by_road(to) {
                    p.drive_after(a.h, car, to);
                    self.stage = Stage::Trailing { car, seat, after: Some(to), told: now };
                }
                None
            }
            Stage::Leaving { car, told } => {
                if p.vehicle_of(a.h).is_none() {
                    return Some(on_foot);
                }
                if now - told > LEAVES {
                    self.stage = Stage::Leaving { car, told: now };
                    p.leave_vehicle(a.h, car);
                }
                None
            }
        }
    }
}

/// Where the door of this seat is for them. The wheel is only for the vehicles with nobody in them: any side does.
fn side_of(p: &Bridge, a: Actor, (car, seat): Lift) -> Door {
    if p.pos(car).is_none_or(|q| distance(q, a.pos) > AT_IT) {
        return Door::Far;
    }
    p.other_side(a.pos, car, seat).filter(|_| seat >= 0).map_or(Door::There, Door::Around)
}
/// Tells them to get in or, on the other side of the vehicle, to go around it first.
fn tell_to_get_in(p: &Bridge, a: Actor, lift: Lift, of_player: bool) -> Door {
    let door = side_of(p, a, lift);
    match door {
        Door::Around(to) => p.go_to(a.h, to, 2.0),
        _ => p.get_in(a.h, lift.0, lift.1, of_player),
    }
    door
}
