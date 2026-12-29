//! The robberies of the game: a store, a bank or a jewelry store the player holds up the way the game has it. Whoever
//! goes with them does their part: some keep the people there covered without firing, two watch the door, the others spread
//! over the place, and the money the player left behind goes to the gang. Who answers the shots is in `street.rs`. All measured in the game:
//! docs/provas.md.

use crate::bridge::{mm3_64, Bridge, Id, V3};
use crate::cast::{Actor, Cast, Who};
use crate::crew::{key_of, stretch, Crew, Player};
use crate::prompts::distance;
use crate::world::{Kind, Site};
use vicecrew_core::data::WEAPONS;
use vicecrew_core::gang::Gang;
use vicecrew_core::news::News;

/// The relationship groups of who works at these places and of the ones who guard them, and of the police.
pub const CLERKS: u32 = 0x6B06_18A6;
pub const SECURITY: u32 = 0xB85C_6736;
pub const POLICE: u32 = 0xA49E_591C;

const QUIET: u32 = 1;
const ROBBED: u32 = 2;
const SURROUNDED: u32 = 4;
/// The police goes for them. A robbery is never taken as started from here.
const STORMED: u32 = 5;

/// Meters from the player within which someone takes part, and within which there are people to cover.
const TAKES_PART: f32 = 25.0;
const PEOPLE: f32 = 18.0;
/// In a place the game does not have as an interior, how far the player goes before it is over.
const STAYS: f32 = 25.0;
/// Seconds after leaving in which the police still counts as part of it: at least, and at most while it is after them.
const COOLS: f64 = 12.0;
const GETAWAY: f64 = 240.0;
/// The money the game puts on the counter or shows when a drawer opens. It is already there before, inside.
const MONEY: [&str; 4] = ["prop_am_com_cash_pile_used_01a", "prop_am_com_cash_pile_used_02a", "prop_am_com_cash_pile_used_03a", "prop_am_com_cash_pile_used_04a"];
/// Meters around each one who works there in which it is looked for, how far it has to move to be out of the drawer, and
/// how close to the player it is theirs.
const AROUND: f32 = 2.5;
const MOVED: f32 = 0.1;
const OF_PLAYER: f32 = 3.0;
/// Seconds money is left for the player, and seconds someone has to get to it.
const PATIENCE: f64 = 4.0;
const REACHES: f64 = 10.0;
/// Seconds to get to the door and to turn to it, and between two looks at whether someone still aims.
const WALKS: f64 = 10.0;
const TURNS: f64 = 2.0;
/// The cosine of what may be left to turn for it to be done.
const TURNED: f32 = 0.94;
const AIMS: f64 = 3.0;
/// Seconds between two orders.
const STEP: f64 = 0.25;
/// The way the player walks inside: how far apart its points are, and how many of them are kept.
const PACE: f32 = 0.5;
const PACES: usize = 14;
/// Who watches the door stays this far in, the second one a meter further, and to the side of the way when there is room.
const INSIDE: f32 = 2.0;
const ASIDE: [f32; 3] = [1.1, 0.8, 0.6];
/// Whoever has neither a person nor the door keeps watch somewhere around: how many ways are looked at, how far from the
/// player the places are, the farthest first, and how far from everyone else.
const WAYS: usize = 12;
const SPREAD: [f32; 2] = [4.5, 3.2];
const APART: f32 = 2.0;
/// How high the shelves are looked for, from the middle of the body, and how wide a body is.
const LOW: f32 = 0.4;
const WIDE: f32 = 0.35;
/// Meters between who covers someone and that person: closer, everyone would be on top of each other and of the player.
const FROM_THEM: f32 = 3.5;
/// Where the player stopped, after these seconds nobody stays this close: seconds they have to walk to a place with room,
/// and until that is tried again.
const STOPPED: f64 = 1.5;
const ON_TOP: f32 = 2.0;
const STEPS: f64 = 5.0;
const AGAIN: f64 = 6.0;
/// Times they do that for the same person before they do something else.
const MOVES: u32 = 1;
/// The places around are looked for again when the player stops this far from where they were.
const MOVED_ON: f32 = 2.5;
/// Lines of all the robberies, in the log of one session.
const LINES: u32 = 80;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    /// Aims at this person, without firing.
    Cover(Id),
    /// Stays inside the door with the gun in hand, looking out.
    Door(V3, f32),
    /// Stays in a place away from everyone else, with the back to the player.
    Watch(V3, f32),
    /// Goes for this money.
    Money(Id, V3),
}

struct Role {
    key: u16,
    part: Part,
    /// When they were last told, how many times, and until where, for who walks.
    told: Option<(f64, u32, V3)>,
    there: bool,
    /// Who covers someone and was on top of the player: where they go, still aiming, and since when.
    aside: Option<(V3, f64)>,
    moved_at: f64,
    moves: u32,
    /// How far from who they cover they stay.
    far: f32,
}

struct Pile {
    h: Id,
    first: V3,
    last: V3,
    /// Since when it lies out of the drawer.
    free: Option<f64>,
    /// Nobody could get to it.
    given_up: bool,
}

/// Someone who may be covered.
#[derive(Clone, Copy, Debug)]
struct Held {
    h: Id,
    pos: V3,
    guard: bool,
    /// Works there, and is not just somebody who was buying something.
    works: bool,
}

struct Hold {
    site: Site,
    since: f64,
    from: V3,
    interior: i32,
    roles: Vec<Role>,
    held: Vec<Held>,
    piles: Vec<Pile>,
    /// Where the two who watch the door stay and to where they look, once it is known.
    doors: [Option<(V3, f32)>; 2],
    /// Where there is room to stay around the player, and to where one looks from there; and where the player was then.
    spots: Vec<(V3, f32)>,
    around: Option<V3>,
    /// Where the player is stopped, and since when.
    rest: (V3, f64),
    /// Who covered someone and kept ending up on top of the player: they do not cover anybody else.
    roam: Vec<u16>,
    took: i64,
    due: f64,
}

/// The way the player came in: the interior, the last point outside, and by where they walked inside.
struct Way {
    interior: i32,
    out: V3,
    trail: Vec<V3>,
}

#[derive(Default)]
pub struct Heist {
    hold: Option<Hold>,
    /// Since when the player is out of it, while the police still counts, and of which place.
    out: Option<(f64, u32)>,
    way_in: Option<Way>,
    was: Option<(i32, V3)>,
    seen: Vec<Site>,
    /// Those the player walks through: whoever aims does not step aside, and a door is narrow.
    through: Vec<Id>,
    lines: u32,
}

impl Heist {
    pub fn is_on(&self) -> bool {
        self.hold.is_some()
    }
    /// The police and the guards count as part of it: during it, and in the way out.
    pub fn is_hot(&self) -> bool {
        self.is_on() || self.out.is_some()
    }
    /// The game took everyone away.
    pub fn forget(&mut self) {
        *self = Heist { lines: self.lines, ..Self::default() };
    }

    fn say(&mut self, p: &Bridge, line: &str) {
        self.lines += 1;
        if self.lines <= LINES {
            p.log_line(&format!("robbery: {line}{}", if self.lines == LINES { "; no more lines about robberies" } else { "" }));
        }
    }

    /// Every frame: by which door the player goes in.
    pub fn track(&mut self, player: &Player) {
        /// A step this long is not a step: the player was put there.
        const LEAP: f32 = 4.0;
        let Some((interior, pos)) = self.was else { return self.was = Some((player.interior, player.pos)) };
        let away = distance(pos, player.pos);
        if interior != player.interior {
            self.way_in = (player.interior != 0 && away < LEAP).then(|| Way { interior: player.interior, out: pos, trail: vec![player.pos] });
        } else if let Some(w) = self.way_in.as_mut().filter(|w| w.trail.len() < PACES) {
            let step = w.trail.last().map_or(0.0, |x| distance(*x, player.pos));
            if step > LEAP {
                self.way_in = None;
            } else if step >= PACE {
                w.trail.push(player.pos);
            }
        }
        // A point of the way a meter behind: from one frame to the next there is no telling where they were headed.
        if interior != player.interior || away > 1.0 {
            self.was = Some((player.interior, player.pos));
        }
    }

    /// Every 0.5 s, when someone goes with the player: whether there is a robbery going on. What it gave, when it ends.
    pub fn look(&mut self, p: &Bridge, now: f64, player: &Player, cast: &Cast) -> Option<News> {
        let sites = p.robbery_sites();
        if sites != self.seen {
            let line = sites.iter().map(|s| format!("{:08X} of kind {:08X} in state {}", s.id, s.kind, s.state)).collect::<Vec<_>>().join(", ");
            // The ones nobody touched are not news.
            if sites.iter().chain(&self.seen).any(|s| s.state != QUIET) {
                self.say(p, &format!("the game has {}", if line.is_empty() { "no place around".into() } else { line }));
            }
            self.seen = sites.clone();
        }
        let still = |h: &Hold| {
            let there = if h.interior != 0 { player.interior == h.interior } else { distance(h.from, player.pos) < STAYS };
            there && player.car.is_none() && sites.iter().any(|s| s.id == h.site.id && matches!(s.state, ROBBED | SURROUNDED | STORMED))
        };
        if self.hold.as_ref().is_some_and(|h| !still(h)) {
            let news = self.end(p, now);
            if news.is_some() {
                return news;
            }
        }
        if self.hold.is_none() {
            let held = |p: &Bridge| !people(p, player, cast).is_empty();
            // The game takes a second to see that the player left.
            let just_left = |s: &Site| player.interior == 0 && self.out.is_some_and(|o| o.1 == s.id);
            let site = sites.iter().find(|s| !just_left(s) && (s.state == ROBBED || s.state == SURROUNDED && player.interior != 0 && held(p)));
            if let Some(site) = site.filter(|_| player.car.is_none()) {
                self.hold = Some(Hold {
                    site: *site, since: now, from: player.pos, interior: player.interior, roles: Vec::new(), held: Vec::new(), piles: Vec::new(), doors: [None; 2], spots: Vec::new(), around: None,
                    rest: (player.pos, now), roam: Vec::new(), took: 0, due: 0.0,
                });
                self.out = None;
                let door = self.way_in.as_ref().is_some_and(|w| w.interior == player.interior);
                self.say(p, &format!("{:08X} is being robbed, interior {}; the way in is known: {door}", site.id, player.interior));
            }
        }
        if let Some(h) = &mut self.hold {
            h.held = people(p, player, cast);
            h.count_the_money(p, now);
        } else if let Some((since, _)) = self.out {
            let lasts = now - since;
            if lasts > GETAWAY || lasts > COOLS && !p.is_wanted(player.h) {
                self.out = None;
                self.say(p, &format!("the way out took {lasts:.0} s"));
            }
        }
        None
    }

    /// It is over, one way or another: everyone goes with the player again.
    pub fn end(&mut self, p: &Bridge, now: f64) -> Option<News> {
        let h = self.hold.take()?;
        self.out = Some((now, h.site.id));
        self.say(p, &format!("{:08X} is over after {:.0} s, with ${} for the gang", h.site.id, now - h.since, h.took));
        (h.took > 0).then_some(News::Haul(h.took))
    }

    /// Every frame, though nobody is told anything twice in 0.25 s: who does what, and doing it. In the middle of a fight
    /// nobody has a part. True when money came in.
    pub fn play(&mut self, p: &Bridge, now: f64, g: &mut Gang, cast: &Cast, crew: &mut Crew, player: &Player, calm: bool) -> bool {
        self.make_way(p, g, cast, player);
        let Some(mut h) = self.hold.take() else {
            crew.take_parts(Vec::new());
            return false;
        };
        if calm && now < h.due {
            self.hold = Some(h);
            return false;
        }
        h.due = now + STEP;
        let way_in = self.way_in.as_ref().filter(|w| w.interior == player.interior);
        let mut lines = Vec::new();
        let before = h.took;
        if calm {
            h.deal(p, now, g, cast, crew, player, way_in, &mut lines);
        } else {
            h.roles.clear();
        }
        crew.take_parts(h.roles.iter().map(|r| r.key).collect());
        h.act(p, now, g, cast, crew, player, &mut lines);
        let took = h.took;
        self.hold = Some(h);
        for line in lines {
            self.say(p, &line);
        }
        took != before
    }

    /// From the start of it until the way out is over, the player walks through whoever goes with them.
    fn make_way(&mut self, p: &Bridge, g: &Gang, cast: &Cast, player: &Player) {
        if !self.is_hot() && self.through.is_empty() {
            return;
        }
        let who: Vec<Id> = if self.is_hot() {
            g.crew.iter().filter(|m| m.follows && m.is_well()).filter_map(|m| cast.get(Who::Member(key_of(m)))).map(|a| a.h).collect()
        } else {
            Vec::new()
        };
        self.through.retain(|h| {
            let stays = who.contains(h);
            if !stays && p.exists(*h) {
                p.bump_again(*h);
            }
            stays
        });
        for h in who {
            if !self.through.contains(&h) {
                p.let_through(h, player.h);
                self.through.push(h);
            }
        }
    }
}

/// Who works there and whoever has the hands up: guards, then who works there, then the others, the closest first. Some stores share a wall: with
/// someone in the same one as the player, nobody next door counts.
fn people(p: &Bridge, player: &Player, cast: &Cast) -> Vec<Held> {
    let side = p.side_of(player.h);
    let mut v: Vec<Held> = p.everything(Kind::Person, player.pos, PEOPLE).into_iter().filter(|h| *h != player.h && !cast.is_ours(*h)).filter_map(|h| {
        let of = p.side_of(h);
        let up = p.has_surrendered(h);
        let counts = of != side && of != POLICE && (up || of == CLERKS || of == SECURITY) && !p.is_down(h);
        counts.then_some(())?;
        Some(Held { h, pos: p.pos(h)?, guard: of == SECURITY && !up, works: of == CLERKS || of == SECURITY })
    }).collect();
    let inside: Vec<bool> = v.iter().map(|x| player.interior != 0 && p.interior_of(x.h) == player.interior).collect();
    if inside.contains(&true) {
        let mut inside = inside.into_iter();
        v.retain(|_| inside.next() == Some(true));
    }
    v.sort_by(|a, b| (!a.guard, !a.works).cmp(&(!b.guard, !b.works)).then(distance(a.pos, player.pos).total_cmp(&distance(b.pos, player.pos))));
    v
}

/// Where the one who watches the door stays: where the player walked, so there is floor, and to the side of it if nothing
/// is in the way there. Facing the way out. Nothing until the player is that far in. Asking the game for a free spot
/// takes it 4 to 8 ms, and in a small store that spot is on the other side of a shelf.
fn beside_the_door(p: &Bridge, me: Id, w: &Way, i: usize) -> Option<(V3, f32)> {
    let start = *w.trail.first()?;
    let n = w.trail.iter().position(|q| distance(*q, start) >= INSIDE + i as f32)?;
    let (base, before) = (w.trail[n], w.trail[n.checked_sub(1)?]);
    let (x, y) = (base[0] - before[0], base[1] - before[1]);
    let d = x.hypot(y).max(0.01);
    let at = |aside: f32| [base[0] - y / d * aside, base[1] + x / d * aside, base[2]];
    let low = |q: V3| [q[0], q[1], q[2] - LOW];
    let side = if i == 0 { 1.0 } else { -1.0 };
    let spots = ASIDE.iter().flat_map(|a| [a * side, -a * side]);
    let aside = spots.into_iter().find(|a| !p.is_blocked(low(base), low(at(a + WIDE * a.signum())), me)).unwrap_or(0.0);
    let q = at(aside);
    Some((q, (q[0] - w.out[0]).atan2(w.out[1] - q[1])))
}

/// Where someone can stay around the player with nothing in between, so that there is floor to get there: one place in
/// each way, as far as it goes. Whoever is there looks away from the player or, with a wall right in front, back to them.
fn around(p: &Bridge, me: Id, from: V3) -> Vec<(V3, f32)> {
    /// Closer than this there is nothing to look at.
    const VIEW: f32 = 2.0;
    let low = |q: V3| [q[0], q[1], q[2] - LOW];
    (0..WAYS).filter_map(|i| {
        let (s, c) = (i as f32 * std::f32::consts::TAU / WAYS as f32).sin_cos();
        let at = |far: f32| [from[0] - s * far, from[1] + c * far, from[2]];
        let far = SPREAD.into_iter().find(|far| !p.is_blocked(low(from), low(at(far + WIDE)), me))?;
        let out = !p.is_blocked(low(at(far)), low(at(far + VIEW)), me);
        Some((at(far), if out { s.atan2(c) } else { (-s).atan2(-c) }))
    }).collect()
}

/// Too close to the player, who stopped here.
fn crowds(rest: (V3, f64), now: f64, q: V3) -> bool {
    now - rest.1 > STOPPED && distance(q, rest.0) < ON_TOP
}

impl Hold {
    /// Which money is out of the drawers. What is only seen once does not count: a drawer that opens moves it.
    fn count_the_money(&mut self, p: &Bridge, now: f64) {
        self.piles.retain(|x| p.exists(x.h));
        for x in &self.held {
            for model in MONEY {
                let Some(h) = p.find_first(mm3_64(model), x.pos, AROUND).filter(|h| self.piles.iter().all(|x| x.h != *h)) else { continue };
                if let Some(at) = p.pos(h) {
                    self.piles.push(Pile { h, first: at, last: at, free: None, given_up: false });
                }
            }
        }
        for x in &mut self.piles {
            let Some(at) = p.pos(x.h) else { continue };
            // On the way to the counter it is in somebody's hand.
            let rests = distance(at, x.last) < 0.02;
            x.last = at;
            x.free = if rests && distance(at, x.first) > MOVED { x.free.or(Some(now)) } else { None };
        }
    }

    /// The first with a gun covers who is there, the second watches the door, and so on: one for each person and two for the
    /// door. The others spread around, with a gun or without. The last one of all picks up the money the player left.
    #[allow(clippy::too_many_arguments)]
    fn deal(&mut self, p: &Bridge, now: f64, g: &Gang, cast: &Cast, crew: &Crew, player: &Player, way_in: Option<&Way>, lines: &mut Vec<String>) {
        let mut who: Vec<(u16, Actor, bool)> = g.crew.iter().filter(|m| m.follows && m.is_well())
            .filter_map(|m| cast.get(Who::Member(key_of(m))).map(|a| (key_of(m), a, m.weapon.is_some())))
            .filter(|(key, a, _)| distance(a.pos, player.pos) < TAKES_PART && (crew.has_part(*key) || p.vehicle_of(a.h).is_none() && !p.in_gesture(a.h))).collect();
        who.sort_by_key(|w| (!w.2, w.0));
        self.roles.retain(|r| who.iter().any(|w| w.0 == r.key));
        if let Some(w) = way_in {
            for (i, door) in self.doors.iter_mut().enumerate().filter(|x| x.1.is_none()) {
                *door = beside_the_door(p, player.h, w, i);
                if let Some((q, _)) = door {
                    let away = w.trail.iter().map(|x| distance(*x, *q)).fold(f32::MAX, f32::min);
                    lines.push(format!("place {} by the door: {:.1} {:.1} {:.1}, {away:.1} m from the way", i + 1, q[0], q[1], q[2]));
                }
            }
        }
        if distance(self.rest.0, player.pos) > 0.6 {
            self.rest = (player.pos, now);
        }
        if self.around.is_none_or(|q| now - self.rest.1 > STOPPED && distance(q, player.pos) > MOVED_ON) {
            self.spots = around(p, player.h, player.pos);
            self.around = Some(player.pos);
            lines.push(format!("{} places around the player with room", self.spots.len()));
        }
        let (held, doors, spots, rest) = (&self.held, self.doors, &self.spots, self.rest);
        let is_there = |h: &Id| held.iter().any(|x| x.h == *h);
        let last = who.len().wrapping_sub(1);
        let (mut covered, mut at_door, mut watched): (Vec<Id>, Vec<Part>, Vec<Part>) = Default::default();
        for (i, (key, _, armed)) in who.iter().enumerate() {
            let now_doing = self.roles.iter().find(|r| r.key == *key).map(|r| r.part);
            let money = (i == last).then(|| match now_doing {
                Some(Part::Money(h, at)) if self.piles.iter().any(|x| x.h == h && !x.given_up) => Some((h, at)),
                _ => self.piles.iter().find(|x| !x.given_up && x.free.is_some_and(|t| now - t > PATIENCE) && distance(x.last, player.pos) > OF_PLAYER).map(|x| (x.h, x.last)),
            }).flatten();
            let to_cover = || {
                let free = |x: &&Held| !covered.contains(&x.h);
                let guard = held.iter().filter(free).find(|x| x.guard);
                let same = match now_doing {
                    Some(Part::Cover(h)) if is_there(&h) && !covered.contains(&h) => held.iter().find(|x| x.h == h).filter(|x| x.guard || guard.is_none()),
                    _ => None,
                };
                same.or(held.iter().find(free)).map(|x| Part::Cover(x.h))
            };
            // One in each place, and each one in the place they already have.
            let door = || {
                let free = |x: &Part| !at_door.contains(x);
                let places = || doors.iter().flatten().filter(|(q, _)| !crowds(rest, now, *q)).map(|(q, turn)| Part::Door(*q, *turn));
                now_doing.filter(|x| free(x) && places().any(|y| y == *x)).or_else(|| places().find(free))
            };
            // As far as it goes from everyone else, and the same one until the end.
            let watch = || {
                let others = || doors.iter().flatten().map(|d| d.0).chain(held.iter().map(|x| x.pos)).chain(watched.iter().filter_map(|x| if let Part::Watch(q, _) = x { Some(*q) } else { None }));
                let room = |q: V3| others().map(|o| distance(o, q)).fold(f32::MAX, f32::min);
                now_doing.filter(|x| matches!(x, Part::Watch(q, _) if !crowds(rest, now, *q)) && !watched.contains(x)).or_else(|| {
                    spots.iter().map(|s| (s, room(s.0))).filter(|x| x.1 > APART).max_by(|a, b| a.1.total_cmp(&b.1)).map(|((q, turn), _)| Part::Watch(*q, *turn))
                })
            };
            let part = match (money, armed, i) {
                (Some((h, at)), ..) => Some(Part::Money(h, at)),
                (_, false, _) => watch(),
                _ if self.roam.contains(key) => door().or_else(watch),
                (_, _, 0) => to_cover().or_else(door),
                (_, _, 2) if held.len() > 1 => to_cover().or_else(door).or_else(watch),
                _ => door().or_else(to_cover).or_else(watch),
            };
            match part {
                Some(Part::Cover(h)) => covered.push(h),
                Some(Part::Door(..)) => at_door.extend(part),
                Some(Part::Watch(..)) => watched.extend(part),
                _ => {}
            }
            if part == now_doing {
                continue;
            }
            self.roles.retain(|r| r.key != *key);
            let Some(part) = part else { continue };
            let call = g.crew.iter().find(|m| key_of(m) == *key).map_or("someone", |m| m.call());
            lines.push(format!("{call} {}", match part {
                Part::Cover(h) => format!("covers {}", if held.iter().any(|x| x.h == h && x.guard) { "a guard" } else { "who works there" }),
                Part::Door(..) => "watches the door".into(),
                Part::Watch(at, _) => format!("keeps watch {:.1} m from the player", distance(at, player.pos)),
                Part::Money(_, at) => format!("goes for the money left {:.1} m from the player", distance(at, player.pos)),
            }));
            self.roles.push(Role { key: *key, part, told: None, there: false, aside: None, moved_at: f64::MIN, moves: 0, far: FROM_THEM });
        }
    }

    /// Each one at their part. They are only told again when it did not work: a new order cuts the one before.
    #[allow(clippy::too_many_arguments)]
    fn act(&mut self, p: &Bridge, now: f64, g: &mut Gang, cast: &Cast, crew: &Crew, player: &Player, lines: &mut Vec<String>) {
        let mut done = Vec::new();
        // Where each one is going to stay, and not where they are on the way there.
        let place_of = |r: &Role| match r.part {
            Part::Door(q, _) | Part::Watch(q, _) => Some(q),
            _ => r.aside.map(|x| x.0).or_else(|| cast.get(Who::Member(r.key)).map(|a| a.pos)),
        };
        let mut taken: Vec<(u16, V3)> = self.roles.iter().filter_map(|r| Some((r.key, place_of(r)?))).collect();
        for r in &mut self.roles {
            // Until the crew lets go of them they are still in what they did before.
            let Some(a) = cast.get(Who::Member(r.key)).filter(|_| crew.is_free(r.key)) else {
                r.told = None;
                continue;
            };
            let Some(m) = g.crew.iter().find(|m| key_of(m) == r.key) else { continue };
            let (call, gun) = (m.call(), m.weapon.map(|w| WEAPONS[w as usize].hash));
            let ready = || if let Some(gun) = gun.filter(|gun| p.has_gun(a.h, *gun)) { p.hold_gun(a.h, gun) };
            match r.part {
                // Gone since the last look: at the next one they get something else to do.
                Part::Cover(who) if !p.exists(who) => {}
                Part::Cover(_) if r.aside.is_some_and(|(q, since)| now - since < STEPS && (a.pos[0] - q[0]).hypot(a.pos[1] - q[1]) > 0.7) => {}
                Part::Cover(who) if r.aside.take().is_some() => {
                    // Closer to who they cover would be on top of the player again.
                    r.far = p.pos(who).map_or(FROM_THEM, |q| distance(a.pos, q)).max(FROM_THEM);
                    p.keep_covered(a.h, who, r.far);
                    r.told = Some((now, 1, a.pos));
                }
                Part::Cover(who) if r.told.is_some() && now - r.moved_at > AGAIN && crowds(self.rest, now, a.pos) => {
                    (r.moved_at, r.moves) = (now, r.moves + 1);
                    if r.moves > MOVES {
                        self.roam.push(r.key);
                        lines.push(format!("{call} keeps ending up on top of the player: does something else"));
                        continue;
                    }
                    // From there they still have to see who they cover.
                    let high = |q: V3| [q[0], q[1], q[2] + LOW];
                    let sees = |q: V3| p.pos(who).is_some_and(|at| !p.is_blocked(high(q), high(at), a.h));
                    let others = || taken.iter().filter(|x| x.0 != r.key).map(|x| x.1).chain(self.held.iter().map(|x| x.pos));
                    let room = |q: V3| others().map(|o| distance(o, q)).fold(f32::MAX, f32::min);
                    let mut spots: Vec<(V3, f32)> = self.spots.iter().map(|s| (s.0, room(s.0))).filter(|s| s.1 > APART && distance(s.0, player.pos) > ON_TOP).collect();
                    spots.sort_by(|a, b| b.1.total_cmp(&a.1));
                    let to = spots.into_iter().map(|s| s.0).find(|q| sees(*q));
                    lines.push(format!("{call} is on top of the player: {}", to.map_or("no room around".into(), |q| format!("goes {:.1} m away", distance(q, player.pos)))));
                    if let Some(q) = to {
                        ready();
                        p.go_covering(a.h, q, who);
                        r.aside = Some((q, now));
                        taken.iter_mut().filter(|x| x.0 == r.key).for_each(|x| x.1 = q);
                    }
                }
                Part::Cover(who) => match r.told {
                    Some((at, n, q)) => if now - at > AIMS && !p.is_aiming(a.h) {
                        if n == 2 {
                            lines.push(format!("{call} was told {n} times and does not aim"));
                        }
                        ready();
                        p.keep_covered(a.h, who, r.far);
                        r.told = Some((now, n + 1, q));
                    } else if now - at > AIMS {
                        r.told = Some((now, n, q));
                    },
                    None => {
                        ready();
                        p.keep_covered(a.h, who, r.far);
                        r.told = Some((now, 1, a.pos));
                    }
                },
                Part::Door(q, turn) | Part::Watch(q, turn) => {
                    let away = (a.pos[0] - q[0]).hypot(a.pos[1] - q[1]);
                    match r.told {
                        _ if r.there && away > 3.0 => (r.there, r.told) = (false, None),
                        // Once turned there is nothing else to do, and the group of the game would have them come back.
                        Some((at, 1, _)) if r.there && (now - at > TURNS || p.heading(a.h).is_some_and(|h| (turn - h).cos() > TURNED)) => {
                            p.stand(a.h);
                            ready();
                            r.told = Some((now, 2, q));
                        }
                        _ if r.there => {}
                        Some((at, ..)) if away < 0.6 || now - at > WALKS => {
                            ready();
                            p.turn_to(a.h, turn);
                            (r.there, r.told) = (true, Some((now, 1, q)));
                            lines.push(format!("{call} is {away:.1} m from their place"));
                        }
                        Some((_, _, next)) if next == q || distance(a.pos, next) > 3.0 => {}
                        _ => {
                            let next = stretch(p, a.pos, q);
                            ready();
                            p.go_to(a.h, next, 2.0);
                            r.told = Some((now, 1, next));
                        }
                    }
                }
                Part::Money(h, q) => {
                    let away = (a.pos[0] - q[0]).hypot(a.pos[1] - q[1]);
                    match r.told {
                        _ if !p.exists(h) => done.push(h),
                        _ if away < 1.6 && (a.pos[2] - q[2]).abs() < 2.0 => {
                            p.pick_up(h);
                            let worth = g.haul();
                            self.took += worth;
                            done.push(h);
                            lines.push(format!("{call} picked up ${worth}"));
                        }
                        Some((at, ..)) if now - at > REACHES => {
                            lines.push(format!("{call} could not get to the money: {away:.1} m left"));
                            self.piles.iter_mut().filter(|x| x.h == h).for_each(|x| x.given_up = true);
                        }
                        Some(_) => {}
                        None => {
                            p.go_to(a.h, stretch(p, a.pos, q), 2.0);
                            r.told = Some((now, 1, q));
                        }
                    }
                }
            }
        }
        self.piles.retain(|x| !done.contains(&x.h));
    }
}
