//! The gang and its rules: people, work, stock, money, territories and rivals. Nothing here knows the game: time comes
//! in game minutes, and what happened goes out as `News`.

use crate::data::*;
use crate::lang::t;
use crate::news::News;
use crate::places::PLACES;
use crate::turf;
use std::f32::consts::FRAC_PI_2;

pub const DAY: i64 = 1440;
pub const CREW_MAX: usize = 20;
/// How many can walk with the player at once.
pub const FOLLOWERS: usize = 4;
/// A vehicle the mod made cannot be taken out of the game: there are few, and each is made only once.
pub const RIDES_MAX: usize = 6;
/// What one shelf keeps, of material and of goods.
pub const PER_SHELF: u32 = 60;
pub const SHELF_PRICES: [i64; 3] = [8_000, 15_000, 25_000];
pub const BENCH_PRICE: i64 = 12_000;
/// People who can work at one bench.
pub const PER_BENCH: usize = 2;
/// A place pays for itself in some weeks of the game: from 25 to 145 days.
pub const TURF_PER_HOUR: i64 = 100;
pub const GIFT: i64 = 5_000;
pub const GIFT_GOOD: i32 = 10;
pub const DEAL: i64 = 15_000;
/// Relation with a gang: from here down it attacks; from here up it takes a deal.
pub const HOSTILE: i32 = -30;
pub const FRIENDLY: i32 = 40;
/// Game minutes between the warning and the attack.
pub const WARNING: i64 = 120;
/// How long someone hurt stays away.
pub const HURT: u16 = 720;
/// Hours of work until each level.
const LEVELS: [u16; 5] = [0, 24, 72, 168, 336];
pub const NAME_MAX: usize = 18;

/// A place in the world and where it faces, in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub heading: f32,
}
impl Spot {
    /// Another place on the same floor, facing the same way: `x` to its right and `y` to its back.
    pub fn moved(self, x: f32, y: f32) -> Spot {
        let (s, c) = self.heading.sin_cos();
        Spot { x: self.x + x * c - y * s, y: self.y + x * s + y * c, ..self }
    }
}

/// The furniture of the headquarters: each kind of thing the gang keeps has its own, and each piece stands where the player
/// put it. The spot of one is on the floor, also for what hangs on the wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Thing {
    /// The keys of the vehicles, on the wall.
    Keys,
    /// The cash.
    Safe,
    Guns,
    /// The vests in a locker, and the medkits in the box on the wall next to it.
    Gear,
    /// The product, one shelf for each the gang bought.
    Shelf(u8),
    /// The material, in drums.
    Drums,
    Bench(u8),
}
/// How many there can be in all.
pub const THINGS: usize = 11;
/// Between two pieces placed one after the other.
const GAP: f32 = 0.12;
/// What stays free in front of a piece, for who uses it and who walks by.
const PASSAGE: f32 = 0.8;

/// Would these two touch, each one with this much more in front of it?
fn meet(a: (Thing, Spot, f32), b: (Thing, Spot, f32)) -> bool {
    let corners = |(of, s, more): (Thing, Spot, f32)| {
        let [left, right, back, front] = of.size();
        [(-left, -front - more), (right, -front - more), (right, back), (-left, back)].map(|(x, y)| s.moved(x, y))
    };
    let (turn_a, turn_b) = (a.1.heading, b.1.heading);
    let level = (a.1.z - b.1.z).abs() < 2.0;
    let (a, b) = (corners(a), corners(b));
    // On one of their four sides there is always a line between two things that do not touch.
    level && [turn_a, turn_a + FRAC_PI_2, turn_b, turn_b + FRAC_PI_2].iter().all(|turn| {
        let (s, c) = turn.sin_cos();
        let ends = |q: &[Spot; 4]| q.iter().map(|p| p.x * c + p.y * s).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
        let ((low, high), (other_low, other_high)) = (ends(&a), ends(&b));
        low < other_high && other_low < high
    })
}

impl Thing {
    /// From left to right along the wall: the order in which they are placed one after the other.
    pub const ALL: [Thing; THINGS] = [
        Thing::Keys, Thing::Safe, Thing::Guns, Thing::Gear, Thing::Shelf(0), Thing::Shelf(1), Thing::Shelf(2), Thing::Shelf(3), Thing::Drums, Thing::Bench(0), Thing::Bench(1),
    ];
    pub fn number(self) -> usize {
        Thing::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
    /// How far it goes from its spot, for who looks at it: to the left, to the right, to the back and to the front. Taken
    /// from the models, inside the game.
    pub fn size(self) -> [f32; 4] {
        match self {
            Thing::Keys => [0.18, 0.18, 0.0, 0.055],
            Thing::Safe => [0.387, 0.387, 0.296, 0.482],
            Thing::Guns => [0.45, 0.45, 0.227, 0.261],
            Thing::Gear => [0.35, 0.77, 0.235, 0.281],
            Thing::Shelf(_) => [0.953, 0.953, 0.0, 0.663],
            Thing::Drums => [0.95, 0.95, 0.0, 0.87],
            Thing::Bench(_) => [0.923, 0.923, 0.014, 0.76],
        }
    }
    /// The spot of `next` to the right of this one, both with the back on the same line.
    pub fn beside(self, at: Spot, next: Thing) -> Spot {
        let ([_, right, back, _], [left, _, back_of_next, _]) = (self.size(), next.size());
        at.moved(right + GAP + left, back - back_of_next)
    }
    /// Would the two be one inside the other?
    pub fn overlaps(self, at: Spot, other: Thing, there: Spot) -> bool {
        meet((self, at, 0.0), (other, there, 0.0))
    }
    /// Would one be in the way of who uses the other?
    pub fn crowds(self, at: Spot, other: Thing, there: Spot) -> bool {
        meet((self, at, PASSAGE), (other, there, 0.0)) || meet((self, at, 0.0), (other, there, PASSAGE))
    }
    /// It only stands with a wall behind: all of it hangs there, or a part.
    pub fn hangs(self) -> bool {
        matches!(self, Thing::Keys | Thing::Gear)
    }
    pub fn title(self) -> &'static str {
        match self {
            Thing::Keys => t("Key rack"),
            Thing::Safe => t("Safe"),
            Thing::Guns => t("Gun locker"),
            Thing::Gear => t("Vest locker"),
            Thing::Shelf(_) => t("Product shelf"),
            Thing::Drums => t("Material drums"),
            Thing::Bench(_) => t("Workbench"),
        }
    }
    /// What it is for.
    pub fn keeps(self) -> &'static str {
        match self {
            Thing::Keys => t("The keys of the gang's vehicles"),
            Thing::Safe => t("The gang's cash"),
            Thing::Guns => t("The weapons nobody is using"),
            Thing::Gear => t("The vests, and the medkits in the box next to it"),
            Thing::Shelf(_) => t("The product ready to sell"),
            Thing::Drums => t("What product is made of"),
            Thing::Bench(_) => t("Two people make product here"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Job {
    #[default]
    Idle,
    Gather,
    Make,
    Sell,
    Guard,
}

impl Job {
    pub const ALL: [Job; 5] = [Job::Gather, Job::Make, Job::Sell, Job::Guard, Job::Idle];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    /// A place in `MEN` or `WOMEN`.
    pub name: u8,
    pub look: u8,
    pub job: Job,
    pub weapon: Option<u8>,
    pub vest: bool,
    /// Hours of work.
    pub xp: u16,
    pub loyalty: u8,
    /// Minutes until well again.
    pub hurt: u16,
    /// Walks with the player and does not work.
    pub follows: bool,
    /// The face and clothes they came with, by the number of the game; zero until someone saw them.
    pub outfit: u32,
}

impl Member {
    pub fn call(&self) -> &'static str {
        let list: &[&str] = if self.is_woman() { &WOMEN } else { &MEN };
        list[self.name as usize % list.len()]
    }
    pub fn is_woman(&self) -> bool {
        LOOKS[self.look as usize % LOOKS.len()].woman
    }
    /// The voice they have for good: the same person never comes with another.
    pub fn voice(&self) -> u32 {
        let voices = LOOKS[self.look as usize % LOOKS.len()].voices;
        voices[self.name as usize % voices.len()]
    }
    pub fn level(&self) -> u32 {
        LEVELS.iter().filter(|h| self.xp >= **h).count() as u32
    }
    /// How far to the next level, from 0 to 1.
    pub fn progress(&self) -> f32 {
        let i = self.level() as usize;
        LEVELS.get(i).map_or(1.0, |next| (self.xp - LEVELS[i - 1]) as f32 / (next - LEVELS[i - 1]) as f32)
    }
    pub fn wage(&self) -> i64 {
        150 + 50 * self.level() as i64
    }
    pub fn is_well(&self) -> bool {
        self.hurt == 0
    }
    pub fn works(&self, job: Job) -> bool {
        self.job == job && self.is_well() && !self.follows
    }
    fn pace(&self) -> f32 {
        1.0 + 0.15 * (self.level() - 1) as f32
    }
    /// What this person counts in a fight nobody sees.
    pub fn power(&self) -> u32 {
        1 + self.level() + self.weapon.map_or(0, |w| WEAPONS[w as usize].power) + if self.vest { 2 } else { 0 }
    }
}

/// Someone on the street who would join.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub member: Member,
    pub price: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stock {
    pub material: u32,
    pub goods: [u32; 3],
    pub guns: [u8; 12],
    pub vests: u8,
    pub medkits: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Owned {
    pub ride: u8,
    /// Where it was parked last; empty until the player says where it is delivered.
    pub spot: Option<Spot>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hq {
    /// One of the 40.
    pub place: u8,
    pub pos: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attack {
    pub by: u8,
    pub place: u8,
    pub left: i64,
    /// They are there: the plugin says how it ended.
    pub here: bool,
}

/// What the day gave.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub gathered: u32,
    pub made: u32,
    pub sold: u32,
    pub income: i64,
    pub turf: i64,
}

/// What was already said about the work, so as not to say it every hour.
pub mod told {
    pub const FULL: u8 = 1;
    pub const DRY: u8 = 2;
    pub const NOTHING_TO_SELL: u8 = 4;
    pub const NO_ROOM: u8 = 8;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Follow,
    Back,
    All(Job),
    Report,
}

impl Order {
    /// The ones that fit in the game's own conversation, which takes eight.
    pub const ALL: [Order; 7] =
        [Order::Follow, Order::Back, Order::All(Job::Gather), Order::All(Job::Make), Order::All(Job::Sell), Order::All(Job::Guard), Order::Report];
}

/// The most doors with a keypad, in all and at each place, and the digits of the code.
pub const DOORS_MAX: usize = 22;
pub const DOORS_EACH: usize = 12;
/// The most doors that are remembered to go without one.
pub const PLAIN_MAX: usize = 16;
pub const CODE_LENGTH: usize = 4;

/// A door or a garage from a place of the gang to the street, with the gang's keypad next to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Door {
    /// The number the game gives to it.
    pub id: u64,
    /// Its hinge, which tells it from the others; how it is turned when closed; and how far the handle is from the hinge.
    pub pos: [f32; 3],
    pub heading: f32,
    pub width: f32,
    /// Kept open: anyone goes through, and it still closes behind them. If not, it locks when it closes and only opens when
    /// it is told to.
    pub open: bool,
    /// The street is on the side the door faces.
    pub faces_out: bool,
    /// Before the keypad anyone could open it.
    pub was_free: bool,
    /// Who put the keypad there, as the game numbers the ones the player can be; 0 when it is not known.
    pub by: u32,
}

/// Wider than this it is a garage.
pub const WIDE: f32 = 2.2;

impl Door {
    /// Is it of this one? What is not known is not held against anyone.
    pub fn is_of(&self, who: u32) -> bool {
        self.by == 0 || who == 0 || self.by == who
    }
    /// How a door that goes without a keypad is remembered.
    pub fn mark(id: u64) -> u32 {
        id as u32 ^ (id >> 32) as u32
    }
    /// As every door to the street comes: nobody touched it yet.
    pub fn is_as_given(&self) -> bool {
        !self.open && self.by == 0
    }
    pub fn is_garage(&self) -> bool {
        self.width.abs() > WIDE
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gang {
    pub founded: bool,
    pub name: String,
    pub color: u8,
    pub cash: i64,
    pub hq: Option<Hq>,
    /// Who has each of the 40 places.
    pub owners: [u8; 40],
    pub relations: [i32; 8],
    pub partners: [bool; 8],
    /// Who already got today's gift.
    pub gifted: [bool; 8],
    pub crew: Vec<Member>,
    pub stock: Stock,
    pub makes: u8,
    pub shelves: u8,
    pub benches: u8,
    pub rides: Vec<Owned>,
    /// Where each piece of furniture is, in the order of `Thing::ALL`.
    pub things: [Option<Spot>; THINGS],
    pub gate: Option<Spot>,
    pub doors: Vec<Door>,
    /// The doors to the street whose keypad the player took off: none comes back to them by itself.
    pub plain: Vec<u32>,
    /// One bit for each place with the lights out.
    pub dark: u64,
    /// The player knows the app is on another page of the phone.
    pub knows_page: bool,
    /// The code of every keypad; empty until the player chooses it.
    pub code: Option<u16>,
    pub attack: Option<Attack>,
    /// Minutes until some gang thinks of attacking.
    pub calm: i64,
    /// Minutes of the current day of the gang.
    pub minute: i64,
    pub today: Report,
    pub yesterday: Report,
    pub told: u8,
    /// Parts of a unit left from the last hour: gathered, made and sold.
    pub carry: [f32; 3],
    pub seed: u64,
}

impl Gang {
    pub fn new(seed: u64) -> Self {
        let mut g = Gang {
            founded: false,
            name: String::new(),
            color: 0,
            cash: 0,
            hq: None,
            owners: std::array::from_fn(|i| PLACES[i].owner),
            relations: [0; 8],
            partners: [false; 8],
            gifted: [false; 8],
            crew: Vec::new(),
            stock: Stock { material: 20, ..Default::default() },
            makes: 0,
            shelves: 1,
            benches: 1,
            rides: Vec::new(),
            things: [None; THINGS],
            gate: None,
            doors: Vec::new(),
            plain: Vec::new(),
            dark: 0,
            knows_page: false,
            code: None,
            attack: None,
            calm: 2 * DAY,
            minute: 0,
            today: Report::default(),
            yesterday: Report::default(),
            told: 0,
            carry: [0.0; 3],
            seed: seed | 1,
        };
        for i in 0..8 {
            g.relations[i] = g.dice(25) as i32 - 15;
        }
        g
    }

    /// A number from 0 to `n - 1`.
    pub fn dice(&mut self, n: u64) -> u64 {
        // splitmix64
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.seed;
        z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ z >> 31) % n.max(1)
    }
    fn chance(&mut self, percent: f32) -> bool {
        (self.dice(10_000) as f32) < percent * 100.0
    }

    // Looking ----------------------------------------------------------------------------------------------------------

    pub fn call(&self) -> &str {
        if self.name.is_empty() { "ViceCrew" } else { &self.name }
    }
    pub fn rgb(&self) -> Rgb {
        COLORS[self.color as usize % COLORS.len()].1
    }
    /// What paints the ground of a place on the map: see `COLORS`.
    pub fn on_map(&self) -> u32 {
        COLORS[self.color as usize % COLORS.len()].2
    }
    pub fn turf(&self) -> usize {
        self.owners.iter().filter(|o| **o == OURS).count()
    }
    pub fn of(&self, faction: u8) -> usize {
        self.owners.iter().filter(|o| **o == faction).count()
    }
    pub fn crew_max(&self) -> usize {
        (4 + 2 * self.turf()).min(CREW_MAX)
    }
    /// Only what stands somewhere holds anything. Without a shelf there is still a corner for the first ones.
    pub fn room(&self) -> u32 {
        self.shelves_up().count().max(1) as u32 * PER_SHELF
    }
    pub fn spot(&self, thing: Thing) -> Option<Spot> {
        self.things[thing.number()]
    }
    pub fn put(&mut self, thing: Thing, at: Option<Spot>) {
        self.things[thing.number()] = at;
    }
    /// The furniture the gang has, wherever it is.
    pub fn furniture(&self) -> impl Iterator<Item = Thing> + '_ {
        Thing::ALL.into_iter().filter(|t| match t {
            Thing::Shelf(i) => *i < self.shelves,
            Thing::Bench(i) => *i < self.benches,
            _ => true,
        })
    }
    /// What already has a place, and where.
    pub fn placed(&self) -> impl Iterator<Item = (Thing, Spot)> + '_ {
        self.furniture().filter_map(|t| Some((t, self.spot(t)?)))
    }
    /// What still has none.
    pub fn unplaced(&self) -> impl Iterator<Item = Thing> + '_ {
        self.furniture().filter(|t| self.spot(*t).is_none())
    }
    pub fn shelves_up(&self) -> impl Iterator<Item = Spot> + '_ {
        self.placed().filter(|(t, _)| matches!(t, Thing::Shelf(_))).map(|(_, s)| s)
    }
    pub fn benches_up(&self) -> impl Iterator<Item = Spot> + '_ {
        self.placed().filter(|(t, _)| matches!(t, Thing::Bench(_))).map(|(_, s)| s)
    }
    /// Its name, with a number when there is another one.
    pub fn name_of(&self, thing: Thing) -> String {
        match thing {
            Thing::Shelf(i) if self.shelves > 1 => format!("{} {}", thing.title(), i + 1),
            Thing::Bench(i) if self.benches > 1 => format!("{} {}", thing.title(), i + 1),
            _ => thing.title().into(),
        }
    }
    /// Does this job have where to be done?
    pub fn has_place_for(&self, job: Job) -> bool {
        match job {
            Job::Gather => self.spot(Thing::Drums).is_some(),
            Job::Make => self.benches_up().next().is_some(),
            Job::Sell => self.shelves_up().next().is_some(),
            _ => true,
        }
    }
    pub fn goods(&self) -> u32 {
        self.stock.goods.iter().sum()
    }
    /// What the goods are worth on the street today.
    pub fn worth(&self) -> i64 {
        GOODS.iter().zip(self.stock.goods).map(|(g, n)| (g.price * n as i64) as f32 * self.price_factor()).sum::<f32>() as i64
    }
    /// Each partner opens more doors: the street pays 10% more.
    pub fn price_factor(&self) -> f32 {
        1.0 + 0.1 * self.partners.iter().filter(|p| **p).count() as f32
    }
    pub fn wages(&self) -> i64 {
        self.crew.iter().map(Member::wage).sum()
    }
    pub fn working(&self, job: Job) -> usize {
        self.crew.iter().filter(|m| m.works(job)).count()
    }
    pub fn followers(&self) -> usize {
        self.crew.iter().filter(|m| m.follows).count()
    }
    fn of_kind(&self, kind: Kind) -> usize {
        self.rides.iter().filter(|r| RIDES[r.ride as usize].kind == kind).count()
    }
    /// A gang without a place is finished: it holds a grudge, but comes for nobody.
    pub fn is_hostile(&self, faction: u8) -> bool {
        self.relations[faction as usize] <= HOSTILE && !self.partners[faction as usize] && self.of(faction) > 0
    }
    pub fn place_name(&self) -> String {
        match self.hq {
            Some(h) => PLACES[h.place as usize].title(),
            None => t("No headquarters").into(),
        }
    }

    /// Units per hour of each job today: gathered, made and sold. Without the drums there is nowhere to gather to, without a
    /// shelf nothing to sell from, and without a workbench nothing is made.
    pub fn paces(&self) -> [f32; 3] {
        let of = |job: Job, most: usize| {
            if !self.has_place_for(job) {
                return 0.0;
            }
            let mut paces: Vec<f32> = self.crew.iter().filter(|m| m.works(job)).map(Member::pace).collect();
            paces.sort_by(|a, b| b.total_cmp(a));
            // An empty sum is -0.0, and the screen would show the sign.
            paces.iter().take(most).sum::<f32>() + 0.0
        };
        [
            4.0 * of(Job::Gather, CREW_MAX) * (1.0 + 0.2 * self.of_kind(Kind::Van).min(3) as f32),
            3.0 * of(Job::Make, self.benches_up().count() * PER_BENCH),
            3.0 * of(Job::Sell, CREW_MAX) * (1.0 + 0.1 * self.of_kind(Kind::Bike).min(3) as f32),
        ]
    }

    // Time -------------------------------------------------------------------------------------------------------------

    /// The game's clock moved this many minutes.
    pub fn skip_ahead(&mut self, minutes: i64) -> Vec<News> {
        let mut news = Vec::new();
        if !self.founded {
            return news;
        }
        let mut left = minutes;
        while left > 0 {
            let step = left.min(60 - self.minute % 60);
            left -= step;
            self.minute += step;
            self.threat(step, &mut news);
            if self.minute % 60 == 0 {
                self.hour(&mut news);
            }
            if self.minute >= DAY {
                self.minute = 0;
                self.day(&mut news);
            }
        }
        news
    }

    /// Says it once, until `ended` is seen.
    fn tell(&mut self, what: u8, happens: bool, news: &mut Vec<News>, make: News) {
        if !happens {
            self.told &= !what;
        } else if self.told & what == 0 {
            self.told |= what;
            news.push(make);
        }
    }

    fn hour(&mut self, news: &mut Vec<News>) {
        for m in self.crew.iter_mut().filter(|m| m.hurt > 0) {
            m.hurt = m.hurt.saturating_sub(60);
            if m.hurt == 0 {
                news.push(News::Healed(m.call()));
            }
        }
        let turf = self.turf() as i64 * TURF_PER_HOUR;
        self.cash += turf;
        self.today.turf += turf;

        let paces = self.paces();
        let mut whole = [0u32; 3];
        for i in 0..3 {
            self.carry[i] = if paces[i] > 0.0 { self.carry[i] + paces[i] } else { 0.0 };
            whole[i] = self.carry[i] as u32;
            self.carry[i] -= whole[i] as f32;
        }
        let room = self.room();

        let got = whole[0].min(room.saturating_sub(self.stock.material));
        self.stock.material += got;
        self.today.gathered += got;
        self.tell(told::FULL, paces[0] > 0.0 && self.stock.material >= room, news, News::Full);

        let good = &GOODS[self.makes as usize];
        let (makes, free) = (paces[1] > 0.0, room.saturating_sub(self.goods()));
        let made = whole[1].min(self.stock.material / good.takes).min(free);
        self.stock.material -= made * good.takes;
        self.stock.goods[self.makes as usize] += made;
        self.today.made += made;
        self.tell(told::NO_ROOM, makes && self.goods() >= room, news, News::NoRoom);
        self.tell(told::DRY, makes && self.stock.material < good.takes, news, News::Dry);

        let mut left = whole[2];
        let factor = self.price_factor();
        for i in (0..3).rev() {
            let n = left.min(self.stock.goods[i]);
            self.stock.goods[i] -= n;
            left -= n;
            let paid = ((GOODS[i].price * n as i64) as f32 * factor) as i64;
            self.cash += paid;
            self.today.income += paid;
            self.today.sold += n;
        }
        self.tell(told::NOTHING_TO_SELL, paces[2] > 0.0 && self.goods() == 0 && left > 0, news, News::NothingToSell);

        for i in 0..self.crew.len() {
            let m = &mut self.crew[i];
            if m.job == Job::Idle || !m.is_well() || m.follows {
                continue;
            }
            let before = m.level();
            m.xp = m.xp.saturating_add(1);
            if m.level() > before {
                news.push(News::LevelUp { name: m.call(), level: m.level() });
            }
        }
        self.trouble(news);
    }

    /// Who sells on the street may meet a rival.
    fn trouble(&mut self, news: &mut Vec<News>) {
        let Some(by) = self.pick_hostile() else { return };
        for i in 0..self.crew.len() {
            if !self.crew[i].works(Job::Sell) {
                continue;
            }
            let risk = 1.5 * if self.crew[i].weapon.is_some() { 0.5 } else { 1.0 };
            if !self.chance(risk) {
                continue;
            }
            let mut lost = 0;
            for g in self.stock.goods.iter_mut().rev() {
                let n = (*g).min(5 - lost);
                *g -= n;
                lost += n;
            }
            self.crew[i].hurt = HURT;
            news.push(News::Jumped { name: self.crew[i].call(), by, lost });
            return;
        }
    }

    fn pick_hostile(&mut self) -> Option<u8> {
        let list: Vec<u8> = (0..8).filter(|f| self.is_hostile(*f)).collect();
        if list.is_empty() {
            return None;
        }
        let n = self.dice(list.len() as u64) as usize;
        Some(list[n])
    }

    fn day(&mut self, news: &mut Vec<News>) {
        self.yesterday = std::mem::take(&mut self.today);
        self.gifted = [false; 8];
        for r in self.relations.iter_mut().filter(|r| **r < 0) {
            *r += 1;
        }
        let (mut paid, mut unpaid, mut gone) = (0, 0, Vec::new());
        for m in &mut self.crew {
            let wage = m.wage();
            if self.cash >= wage {
                self.cash -= wage;
                paid += wage;
                m.loyalty = (m.loyalty + 5).min(100);
            } else {
                unpaid += 1;
                m.loyalty = m.loyalty.saturating_sub(20);
                if m.loyalty == 0 {
                    gone.push(m.call());
                }
            }
        }
        self.crew.retain(|m| m.loyalty > 0);
        news.push(News::Day { report: self.yesterday, wages: paid });
        if unpaid > 0 {
            news.push(News::Unpaid(unpaid));
        }
        news.extend(gone.into_iter().map(News::Left));
    }

    // Attacks ----------------------------------------------------------------------------------------------------------

    fn threat(&mut self, step: i64, news: &mut Vec<News>) {
        if let Some(a) = &mut self.attack {
            if !a.here {
                a.left -= step;
                if a.left <= 0 {
                    a.here = true;
                    news.push(News::Arrived { by: a.by, place: a.place });
                }
            }
            return;
        }
        self.calm -= step;
        if self.calm > 0 {
            return;
        }
        self.calm = DAY * 3 / 2 + self.dice(DAY as u64 * 5 / 2) as i64;
        let ours: Vec<u8> = (0..40).filter(|i| self.owners[*i as usize] == OURS).collect();
        if ours.is_empty() {
            return;
        }
        let Some(by) = self.pick_hostile() else { return };
        let place = ours[self.dice(ours.len() as u64) as usize];
        self.attack = Some(Attack { by, place, left: WARNING, here: false });
        news.push(News::Threat { by, place, minutes: WARNING });
    }

    /// How many people come, or defend a place: fewer when the gang is almost gone.
    pub fn force(&self, faction: u8, place: u8) -> usize {
        let of = self.of(faction);
        let base = PLACES[place as usize].force as usize;
        if of <= 1 { base.max(3) - 2 } else { base }
    }

    /// The attack nobody saw: the guards against them.
    pub fn fight_alone(&mut self) -> Vec<News> {
        let Some(a) = self.attack else { return Vec::new() };
        let at_hq = self.hq.is_some_and(|h| h.place == a.place);
        let ours: u32 = self.crew.iter().filter(|m| m.is_well() && !m.follows)
            .map(|m| if m.job == Job::Guard { m.power() } else if at_hq { m.power() / 2 } else { 0 }).sum();
        let luck = 70 + self.dice(61) as usize;
        let theirs = (10 + self.force(a.by, a.place) * 3 / 2) * luck / 100;
        let won = ours as usize >= theirs;
        let mut news = Vec::new();
        let (dies, hurts) = if won { (0.0, 20.0) } else { (12.0, 45.0) };
        let mut dead = Vec::new();
        for i in 0..self.crew.len() {
            if self.crew[i].job != Job::Guard || !self.crew[i].is_well() || self.crew[i].follows {
                continue;
            }
            if self.chance(dies) {
                dead.push(i);
            } else if self.chance(hurts) {
                self.crew[i].hurt = HURT;
                news.push(News::Fell(self.crew[i].call()));
            }
        }
        for i in dead.into_iter().rev() {
            news.push(News::Died(self.crew.remove(i).call()));
        }
        news.extend(self.end_attack(won));
        news
    }

    /// How the attack ended, whoever fought it.
    pub fn end_attack(&mut self, won: bool) -> Vec<News> {
        let Some(a) = self.attack.take() else { return Vec::new() };
        if won {
            for m in self.crew.iter_mut().filter(|m| m.job == Job::Guard) {
                m.xp = m.xp.saturating_add(4);
            }
            return vec![News::Held { by: a.by, place: a.place }];
        }
        if self.hq.is_some_and(|h| h.place == a.place) {
            let cash = self.cash.max(0) / 4;
            self.cash -= cash;
            self.stock.material = self.stock.material * 6 / 10;
            for g in &mut self.stock.goods {
                *g = *g * 6 / 10;
            }
            return vec![News::Robbed { by: a.by, cash }];
        }
        self.owners[a.place as usize] = a.by;
        self.leave_place(a.place);
        self.check_makes();
        vec![News::Lost { by: a.by, place: a.place }]
    }

    /// Someone picked up money left behind in a robbery: what one of these is worth to the player goes from 40 to 300.
    pub fn haul(&mut self) -> i64 {
        let worth = 40 + 20 * self.dice(14) as i64;
        self.cash += worth;
        worth
    }

    /// The player's gang took a place by force.
    pub fn take(&mut self, place: u8) -> Vec<News> {
        let by = std::mem::replace(&mut self.owners[place as usize], OURS);
        let loot = 2_000 + 500 * self.dice(13) as i64;
        self.cash += loot;
        self.stock.material = (self.stock.material + 20).min(self.room().max(self.stock.material));
        for m in self.crew.iter_mut().filter(|m| m.follows) {
            m.xp = m.xp.saturating_add(8);
        }
        let mut news = vec![News::Taken { place, loot }];
        if by < 8 {
            self.anger(by, 40);
            if self.of(by) == 0 {
                news.push(News::Finished(by));
            }
        }
        news
    }

    /// The attack of the player's gang failed.
    pub fn failed(&mut self, place: u8) -> Vec<News> {
        let owner = self.owners[place as usize];
        if owner < 8 {
            self.relate(owner, -15);
        }
        vec![News::Failed(place)]
    }

    /// A gang was attacked by the player: it does not forget, and its rivals like it.
    pub fn anger(&mut self, by: u8, how_much: i32) {
        let broke = std::mem::take(&mut self.partners[by as usize]);
        self.relate(by, if broke { -2 * how_much } else { -how_much });
        for f in FACTIONS[by as usize].foes {
            self.relate(*f, 10);
        }
    }
    fn relate(&mut self, faction: u8, change: i32) {
        let r = &mut self.relations[faction as usize];
        *r = (*r + change).clamp(-100, 100);
    }

    pub fn gift(&mut self, faction: u8) {
        self.gifted[faction as usize] = true;
        self.relate(faction, GIFT_GOOD);
    }
    pub fn deal(&mut self, faction: u8) {
        self.partners[faction as usize] = true;
        for f in FACTIONS[faction as usize].foes {
            self.relate(*f, -10);
        }
        if self.attack.is_some_and(|a| a.by == faction && !a.here) {
            self.attack = None;
        }
    }

    // People -----------------------------------------------------------------------------------------------------------

    /// Someone who would join, different from everyone in the gang and from the ones in `others`.
    pub fn candidate(&mut self, others: &[Candidate]) -> Candidate {
        let taken = |w: bool, n: u8, crew: &[Member]| crew.iter().chain(others.iter().map(|c| &c.member)).any(|m| m.is_woman() == w && m.name == n);
        let seen = |l: u8| others.iter().any(|c| c.member.look == l);
        let mut look = self.dice(LOOKS.len() as u64) as u8;
        while seen(look) {
            look = (look + 1) % LOOKS.len() as u8;
        }
        let woman = LOOKS[look as usize].woman;
        let names = if woman { WOMEN.len() } else { MEN.len() } as u8;
        let mut name = self.dice(names as u64) as u8;
        for _ in 0..names {
            if !taken(woman, name, &self.crew) {
                break;
            }
            name = (name + 1) % names;
        }
        let xp = [0, 0, 24, 24, 72, 168][self.dice(6) as usize];
        let weapon = self.chance(40.0).then(|| self.dice(4) as u8);
        let member = Member { name, look, job: Job::Idle, weapon, vest: false, xp, loyalty: 60, hurt: 0, follows: false, outfit: 0 };
        let price = 300 + 250 * member.level() as i64 + 50 * self.dice(5) as i64;
        Candidate { member, price }
    }

    pub fn hire(&mut self, c: Candidate) -> bool {
        if self.crew.len() >= self.crew_max() {
            return false;
        }
        self.crew.push(c.member);
        true
    }

    /// The gun and the vest go back to the stash with whoever leaves on good terms.
    pub fn fire(&mut self, i: usize) {
        if i < self.crew.len() {
            let m = self.crew.remove(i);
            if let Some(w) = m.weapon {
                let n = &mut self.stock.guns[w as usize];
                *n = n.saturating_add(1);
            }
            self.stock.vests = self.stock.vests.saturating_add(m.vest as u8);
        }
    }

    /// Someone of the gang went down in the world. Most of the times they get away hurt, more so with a vest.
    pub fn fell(&mut self, i: usize) -> Vec<News> {
        let Some(m) = self.crew.get(i) else { return Vec::new() };
        let dies = if m.vest { 4.0 } else { 15.0 };
        if self.chance(dies) {
            return vec![News::Died(self.crew.remove(i).call())];
        }
        let m = &mut self.crew[i];
        (m.hurt, m.follows) = (HURT, false);
        vec![News::Fell(m.call())]
    }

    /// Gives a gun of the stash, and the one in hand goes back to it.
    pub fn arm(&mut self, i: usize, weapon: Option<u8>) -> bool {
        let Some(m) = self.crew.get_mut(i) else { return false };
        if let Some(w) = weapon {
            if self.stock.guns[w as usize] == 0 {
                return false;
            }
            self.stock.guns[w as usize] -= 1;
        }
        if let Some(old) = std::mem::replace(&mut m.weapon, weapon) {
            let n = &mut self.stock.guns[old as usize];
            *n = n.saturating_add(1);
        }
        true
    }

    /// Starts or stops walking with the player. False when there are already enough.
    pub fn follow(&mut self, i: usize, yes: bool) -> bool {
        if yes && self.followers() >= FOLLOWERS || i >= self.crew.len() || yes && !self.crew[i].is_well() {
            return false;
        }
        self.crew[i].follows = yes;
        true
    }

    pub fn order(&mut self, order: Order) {
        match order {
            Order::Follow => {
                // The best armed go.
                let mut list: Vec<usize> = (0..self.crew.len()).filter(|i| !self.crew[*i].follows).collect();
                list.sort_by_key(|i| std::cmp::Reverse(self.crew[*i].power()));
                for i in list {
                    self.follow(i, true);
                }
            }
            Order::Back => self.crew.iter_mut().for_each(|m| m.follows = false),
            Order::All(job) => {
                for m in &mut self.crew {
                    (m.job, m.follows) = (job, false);
                }
            }
            Order::Report => {}
        }
    }

    // The headquarters -------------------------------------------------------------------------------------------------

    /// Moves the headquarters: what was placed in the old one has to be placed again.
    pub fn settle(&mut self, hq: Hq) {
        self.owners[hq.place as usize] = OURS;
        if self.hq != Some(hq) {
            (self.things, self.gate) = ([None; THINGS], None);
        }
        self.hq = Some(hq);
    }
    /// The place goes back to whoever had it before the gang. With the headquarters goes what was placed there; what the
    /// gang keeps stays with it, for the next one.
    pub fn abandon(&mut self, place: u8) {
        self.owners[place as usize] = PLACES[place as usize].owner;
        if self.attack.is_some_and(|a| a.place == place) {
            self.attack = None;
        }
        if self.hq.is_some_and(|h| h.place == place) {
            (self.hq, self.things, self.gate) = (None, [None; THINGS], None);
        }
        self.leave_place(place);
        self.check_makes();
    }
    /// What the gang has on the walls of a place that is not its own anymore.
    fn leave_place(&mut self, place: u8) {
        let area = turf::of_place(place);
        self.doors.retain(|d| !area.holds(d.pos));
        self.dark &= !(1 << place);
    }
    /// The lights of a place are on until somebody turns them off.
    pub fn is_lit(&self, place: u8) -> bool {
        self.dark >> place & 1 == 0
    }
    pub fn switch_lights(&mut self, place: u8) {
        self.dark ^= 1 << place;
    }
    /// The keypad of this door leaves, and none comes back by itself; the others change places in the list.
    pub fn take_off(&mut self, door: usize) -> bool {
        let is_there = door < self.doors.len();
        if is_there {
            let mark = Door::mark(self.doors.remove(door).id);
            self.plain.retain(|m| *m != mark);
            self.plain.push(mark);
            if self.plain.len() > PLAIN_MAX {
                self.plain.remove(0);
            }
        }
        is_there
    }
    /// A keypad goes to this door. False when there is no room for one more: the ones of other places as they came, which the
    /// gang finds again when it goes there, make room for it.
    pub fn fit(&mut self, door: Door) -> bool {
        let Some(place) = turf::at(self, door.pos) else { return false };
        let area = turf::of_place(place as u8);
        // The player and the mod may ask for the same one at the same moment, and two at one point hide each other.
        if self.doors.iter().any(|d| d.id == door.id) {
            return false;
        }
        if self.doors.iter().filter(|d| area.holds(d.pos)).count() >= DOORS_EACH {
            return false;
        }
        if self.doors.len() >= DOORS_MAX {
            let home = turf::of_hq(self);
            self.doors.retain(|d| !d.is_as_given() || area.holds(d.pos) || home.is_some_and(|h| h.holds(d.pos)));
        }
        let has_room = self.doors.len() < DOORS_MAX;
        if has_room {
            self.plain.retain(|m| *m != Door::mark(door.id));
            self.doors.push(door);
        }
        has_room
    }
    /// The code is chosen by whoever put the first keypad.
    pub fn chooses_the_code(&self, who: u32) -> bool {
        self.doors.first().is_none_or(|d| d.is_of(who))
    }

    /// What is still missing for this job to be done.
    pub fn lacks_for(&self, job: Job) -> Option<&'static str> {
        match job {
            Job::Idle => None,
            _ if self.hq.is_none() => Some(t("The gang needs a headquarters first")),
            _ if self.has_place_for(job) => None,
            Job::Gather => Some(t("Place the material drums first, in Headquarters")),
            Job::Make => Some(t("Place the workbench first, in Headquarters")),
            _ => Some(t("Place the product shelf first, in Headquarters")),
        }
    }

    /// The best the gang can make with the territories it has.
    pub fn can_make(&self, good: usize) -> bool {
        self.turf() >= GOODS[good].turf
    }
    /// A product that needs more territories than the ones left stops being made.
    pub fn check_makes(&mut self) {
        if !self.can_make(self.makes as usize) {
            self.makes = (0..3).rev().find(|g| self.can_make(*g)).unwrap_or(0) as u8;
        }
    }
}

/// Letters a name accepts.
pub fn name_letter(c: char) -> bool {
    c.is_alphanumeric() || " -.'#&!+$".contains(c)
}

/// The name without what does not fit in it.
pub fn clean_name(s: &str) -> String {
    let kept: String = s.chars().filter(|c| name_letter(*c)).collect();
    let joined = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(NAME_MAX).collect::<String>().trim_end().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn someone(job: Job) -> Member {
        Member { name: 0, look: 0, job, weapon: None, vest: false, xp: 0, loyalty: 60, hurt: 0, follows: false, outfit: 0 }
    }
    fn gang(jobs: &[Job]) -> Gang {
        let mut g = Gang::new(7);
        g.founded = true;
        g.relations = [0; 8];
        g.calm = 1_000_000;
        for t in [Thing::Shelf(0), Thing::Drums, Thing::Bench(0)] {
            g.put(t, Some(Spot::default()));
        }
        g.crew = jobs.iter().enumerate().map(|(i, j)| Member { name: i as u8, ..someone(*j) }).collect();
        g
    }

    /// An empty sum of floats is -0.0, and the screen once showed "-0 / h".
    #[test]
    fn nobody_at_work_is_zero_without_a_sign() {
        let mut g = Gang::new(1);
        assert!(g.paces().iter().all(|p| p.is_sign_positive()));
        g.things = [Some(Spot::default()); THINGS];
        assert!(g.paces().iter().all(|p| p.is_sign_positive()), "{:?}", g.paces());
    }

    #[test]
    fn an_hour_of_work_gathers_makes_and_sells() {
        let mut g = gang(&[Job::Gather, Job::Make, Job::Sell]);
        g.stock = Stock { material: 10, goods: [5, 0, 0], ..Default::default() };
        g.skip_ahead(59);
        assert_eq!((g.stock.material, g.stock.goods[0], g.cash), (10, 5, 0), "nothing before the hour closes");
        g.skip_ahead(1);
        // +4 gathered, -3 made; +3 made, -3 sold at 40.
        assert_eq!((g.stock.material, g.stock.goods[0], g.cash), (11, 5, 120));
        assert_eq!((g.today.gathered, g.today.made, g.today.sold, g.today.income), (4, 3, 3, 120));
    }

    #[test]
    fn each_job_stops_without_its_piece_of_furniture() {
        let mut g = gang(&[Job::Gather, Job::Make, Job::Sell]);
        g.stock = Stock { material: 10, goods: [5, 0, 0], ..Default::default() };
        g.put(Thing::Bench(0), None);
        g.skip_ahead(60);
        assert_eq!((g.stock.material, g.today.made, g.today.sold), (14, 0, 3));
        g.put(Thing::Drums, None);
        g.skip_ahead(60);
        assert_eq!((g.stock.material, g.today.sold), (14, 5), "what there is still sells");
        g.stock.goods = [5, 0, 0];
        g.put(Thing::Shelf(0), None);
        let news = g.skip_ahead(120);
        assert_eq!((g.stock.material, g.today.sold, news), (14, 5, vec![]));
        assert_eq!([Job::Gather, Job::Make, Job::Sell, Job::Guard].map(|j| g.lacks_for(j).is_some()), [true; 4], "there is no headquarters");
        g.hq = Some(Hq { place: 3, pos: PLACES[3].pos });
        let why = [Job::Gather, Job::Make, Job::Sell, Job::Guard].map(|j| g.lacks_for(j).unwrap_or(""));
        assert!(why[0].contains("drums") && why[1].contains("workbench") && why[2].contains("shelf") && why[3].is_empty(), "{why:?}");
    }

    /// What was bought and is still in its box holds nothing.
    #[test]
    fn only_the_furniture_that_stands_somewhere_counts() {
        let mut g = gang(&[Job::Make; 4]);
        (g.shelves, g.benches) = (3, 2);
        assert_eq!((g.room(), g.paces()[1]), (PER_SHELF, 6.0));
        assert_eq!(g.unplaced().collect::<Vec<_>>(), [Thing::Keys, Thing::Safe, Thing::Guns, Thing::Gear, Thing::Shelf(1), Thing::Shelf(2), Thing::Bench(1)]);
        g.put(Thing::Shelf(2), Some(Spot::default()));
        g.put(Thing::Bench(1), Some(Spot::default()));
        assert_eq!((g.room(), g.paces()[1]), (2 * PER_SHELF, 12.0));
        // A place kept for one the gang does not have is nothing.
        g.put(Thing::Shelf(3), Some(Spot::default()));
        assert_eq!((g.room(), g.placed().count()), (2 * PER_SHELF, 5));
        assert_eq!((g.name_of(Thing::Shelf(2)), g.name_of(Thing::Safe)), ("Product shelf 3".into(), "Safe".into()));
        g.settle(Hq { place: 3, pos: PLACES[3].pos });
        assert_eq!((g.room(), g.placed().count(), g.unplaced().count()), (PER_SHELF, 0, 10));
    }

    /// Side by side along a wall is fine, also around the corner; one behind the other needs a way between them.
    #[test]
    fn nothing_stands_in_the_way_of_who_uses_a_piece() {
        let safe = Spot { x: 0.0, y: 0.0, z: 3.0, heading: 0.0 };
        let next = Thing::Safe.beside(safe, Thing::Shelf(0));
        assert!(!Thing::Shelf(0).crowds(next, Thing::Safe, safe) && !Thing::Safe.crowds(safe, Thing::Shelf(0), next));
        // Its front is to the south: a shelf there, with its back to the safe, leaves less or more than the way.
        for (gap, crowds) in [(0.5, true), (0.7, true), (0.9, false)] {
            let shelf = safe.moved(0.0, -0.482 - gap);
            assert!(!Thing::Shelf(0).overlaps(shelf, Thing::Safe, safe));
            assert_eq!((Thing::Shelf(0).crowds(shelf, Thing::Safe, safe), Thing::Safe.crowds(safe, Thing::Shelf(0), shelf)), (crowds, crowds), "{gap}");
        }
        // Behind it nobody has to pass, and another floor is another place.
        assert!(!Thing::Shelf(0).crowds(Spot { heading: 2.0 * FRAC_PI_2, ..safe.moved(0.0, 0.4) }, Thing::Safe, safe));
        assert!(!Thing::Safe.crowds(Spot { z: 6.0, ..safe }, Thing::Safe, safe));
        assert_eq!(Thing::ALL.into_iter().filter(|t| t.hangs()).collect::<Vec<_>>(), [Thing::Keys, Thing::Gear]);
    }

    /// Moving to another headquarters leaves the shelves to be placed again: what was on them is kept, and no more comes in.
    #[test]
    fn what_no_longer_fits_is_kept_and_nothing_else_comes_in() {
        let mut g = gang(&[Job::Gather, Job::Gather, Job::Make, Job::Make]);
        g.shelves = 2;
        g.stock.goods = [PER_SHELF, 30, 20];
        g.stock.material = 2 * PER_SHELF;
        let (goods, material) = (g.stock.goods, g.stock.material);
        assert!(g.room() < g.goods());
        g.skip_ahead(300);
        assert_eq!((g.stock.goods, g.stock.material), (goods, material));
    }

    #[test]
    fn a_row_of_furniture_keeps_its_back_to_the_wall_and_never_overlaps() {
        let mut at = Spot { x: 10.0, y: -4.0, z: 2.0, heading: 0.9 };
        // From the wall behind them, and along it.
        let (s, c) = at.heading.sin_cos();
        let seen = |p: Spot| ((p.x - 10.0) * c + (p.y + 4.0) * s, -(p.x - 10.0) * s + (p.y + 4.0) * c);
        let first_back = seen(at).1 + Thing::ALL[0].size()[2];
        for pair in Thing::ALL.windows(2) {
            let next = pair[0].beside(at, pair[1]);
            let ((x, _), (nx, ny)) = (seen(at), seen(next));
            assert!((ny + pair[1].size()[2] - first_back).abs() < 0.001, "{pair:?}");
            assert!((nx - pair[1].size()[0] - x - pair[0].size()[1] - GAP).abs() < 0.001, "{pair:?}");
            assert_eq!((next.z, next.heading), (at.z, at.heading));
            at = next;
        }
        assert!(Thing::ALL.iter().enumerate().all(|(i, t)| t.number() == i));
    }

    #[test]
    fn a_gang_without_places_attacks_nobody() {
        let mut g = gang(&[Job::Guard]);
        g.relations[2] = -100;
        g.owners[27] = OURS;
        assert!(g.is_hostile(2) && g.pick_hostile() == Some(2));
        g.owners.iter_mut().filter(|o| **o == 2).for_each(|o| *o = OURS);
        assert!(!g.is_hostile(2));
        assert_eq!(g.pick_hostile(), None);
        g.calm = 1;
        g.skip_ahead(600);
        assert_eq!(g.attack, None);
    }

    #[test]
    fn one_night_equals_minute_by_minute() {
        let mut a = gang(&[Job::Gather, Job::Gather, Job::Make, Job::Sell, Job::Guard]);
        a.cash = 5_000;
        a.relations[2] = -80;
        a.owners[27] = OURS;
        a.calm = 300;
        let mut b = a.clone();
        let whole = a.skip_ahead(480);
        let bits: Vec<News> = (0..480).flat_map(|_| b.skip_ahead(1)).collect();
        assert_eq!((a, whole), (b, bits));
    }

    #[test]
    fn work_stops_says_it_once_and_comes_back_by_itself() {
        let mut g = gang(&[Job::Gather, Job::Make, Job::Sell]);
        g.stock = Stock { material: 0, ..Default::default() };
        g.crew[0].hurt = 180;
        let told: Vec<News> = (0..2).flat_map(|_| g.skip_ahead(60)).collect();
        assert_eq!(told, [News::Dry, News::NothingToSell], "once each, in two hours");
        assert_eq!(g.today.made, 0);
        // The one who gathers is well again and everything moves.
        let healed = g.skip_ahead(60);
        assert!(healed.contains(&News::Healed(g.crew[0].call())));
        g.skip_ahead(180);
        assert!(g.today.made > 0 && g.today.sold > 0 && g.cash > 0, "{g:?}");

        let mut full = gang(&[Job::Gather]);
        full.stock.material = 59;
        assert_eq!(full.skip_ahead(180), [News::Full]);
        assert_eq!(full.stock.material, 60);
        full.shelves = 2;
        full.put(Thing::Shelf(1), Some(Spot::default()));
        assert!(full.skip_ahead(60).is_empty());
        assert_eq!(full.stock.material, 64);
    }

    #[test]
    fn payday_pays_and_the_unpaid_leave() {
        let mut g = gang(&[Job::Idle, Job::Idle]);
        g.cash = 200;
        let news = g.skip_ahead(DAY);
        // 200 pays one of them.
        assert_eq!((g.cash, g.crew[0].loyalty, g.crew[1].loyalty), (0, 65, 40));
        assert!(news.contains(&News::Unpaid(1)) && news.iter().any(|n| matches!(n, News::Day { wages: 200, .. })));
        let mut left = Vec::new();
        for _ in 0..4 {
            left.extend(g.skip_ahead(DAY).into_iter().filter(|n| matches!(n, News::Left(_))));
        }
        assert_eq!((left.len(), g.crew.len()), (2, 0));
        assert!(g.cash >= 0);
    }

    #[test]
    fn levels_come_with_hours_of_work() {
        let mut g = gang(&[Job::Guard, Job::Idle]);
        g.cash = 100_000;
        let news = g.skip_ahead(DAY);
        assert!(news.contains(&News::LevelUp { name: "Rico", level: 2 }));
        assert_eq!((g.crew[0].level(), g.crew[1].level(), g.crew[0].wage()), (2, 1, 250));
        g.crew[0].xp = 60_000;
        assert_eq!((g.crew[0].level(), g.crew[0].progress()), (5, 1.0));
    }

    #[test]
    fn a_hostile_gang_warns_comes_and_someone_wins() {
        let mut g = gang(&[Job::Guard; 5]);
        g.owners[27] = OURS;
        g.relations[2] = -50;
        g.calm = 10;
        g.cash = 100_000;
        assert_eq!(g.skip_ahead(10), [News::Threat { by: 2, place: 27, minutes: WARNING }]);
        assert!(g.skip_ahead(110).iter().all(|n| !matches!(n, News::Arrived { .. })));
        let news = g.skip_ahead(10);
        assert!(news.contains(&News::Arrived { by: 2, place: 27 }));
        // Until the plugin says how it ended nothing else comes, not even in a whole night.
        assert!(g.skip_ahead(600).iter().all(|n| !matches!(n, News::Arrived { .. } | News::Threat { .. })));
        let mut strong = g.clone();
        strong.crew.iter_mut().for_each(|m| m.weapon = Some(11));
        assert!(matches!(strong.fight_alone().last(), Some(News::Held { by: 2, place: 27 })));
        assert_eq!((strong.owners[27], strong.attack), (OURS, None));
        g.crew.clear();
        assert_eq!(g.fight_alone(), [News::Lost { by: 2, place: 27 }]);
        assert_eq!(g.owners[27], 2);
    }

    #[test]
    fn the_headquarters_is_robbed_but_never_lost() {
        let mut g = gang(&[]);
        g.settle(Hq { place: 27, pos: PLACES[27].pos });
        g.cash = 1_000;
        g.stock = Stock { material: 50, goods: [10, 5, 0], ..Default::default() };
        g.attack = Some(Attack { by: 3, place: 27, left: 0, here: true });
        assert_eq!(g.fight_alone(), [News::Robbed { by: 3, cash: 250 }]);
        assert_eq!((g.cash, g.stock.material, g.stock.goods, g.owners[27]), (750, 30, [6, 3, 0], OURS));
        assert!(g.fight_alone().is_empty() && g.end_attack(false).is_empty(), "twice does nothing");
    }

    #[test]
    fn with_no_enemy_or_no_place_nobody_comes() {
        let mut peace = gang(&[Job::Guard]);
        peace.owners[27] = OURS;
        peace.cash = 1_000_000;
        peace.calm = 1;
        let mut nowhere = peace.clone();
        nowhere.owners[27] = LOCALS;
        nowhere.relations = [-90; 8];
        nowhere.crew.clear();
        for g in [&mut peace, &mut nowhere] {
            for _ in 0..20 {
                assert!(g.skip_ahead(DAY).iter().all(|n| !matches!(n, News::Threat { .. })));
            }
        }
    }

    #[test]
    fn taking_a_place_angers_its_gang_and_pleases_the_rivals() {
        let mut g = gang(&[]);
        g.partners[5] = true;
        let news = g.take(16);
        assert!(matches!(news[..], [News::Taken { place: 16, .. }]) && g.cash >= 2_000);
        // What is picked up in a robbery goes to the same place, and is worth what it is to the player.
        for _ in 0..200 {
            let had = g.cash;
            let got = g.haul();
            assert!((40..=300).contains(&got) && got % 20 == 0 && g.cash == had + got, "{got}");
        }
        assert_eq!((g.owners[16], g.relations[5], g.partners[5]), (OURS, -80, false), "a broken deal counts twice");
        assert_eq!((g.relations[4], g.relations[6]), (10, 10));
        // The last place of a gang.
        for i in 17..20 {
            g.take(i);
        }
        assert!(g.take(20).contains(&News::Finished(5)));
        assert_eq!(g.crew_max(), 14);
    }

    #[test]
    fn a_deal_needs_nothing_else_and_pays_more_on_the_street() {
        let mut g = gang(&[]);
        g.stock.goods = [10, 0, 0];
        assert_eq!(g.worth(), 400);
        g.attack = Some(Attack { by: 0, place: 27, left: 50, here: false });
        g.deal(0);
        assert_eq!((g.worth(), g.attack, g.relations[1], g.relations[3]), (440, None, -10, -10));
        g.relations[0] = -100;
        assert!(!g.is_hostile(0));
    }

    #[test]
    fn guns_go_from_the_stash_to_the_hand_and_back() {
        let mut g = gang(&[Job::Guard]);
        g.stock.guns[4] = 1;
        assert!(g.arm(0, Some(4)) && !g.arm(0, Some(7)), "there is only one kind");
        assert_eq!((g.crew[0].weapon, g.stock.guns[4]), (Some(4), 0));
        g.crew[0].vest = true;
        g.fire(0);
        assert_eq!((g.stock.guns[4], g.stock.vests, g.crew.len()), (1, 1, 0));
        g.fire(0);
        assert!(!g.arm(3, None) && g.fell(9).is_empty());
    }

    #[test]
    fn who_falls_in_a_fight_mostly_comes_back() {
        let run = |vest: bool| {
            let mut g = gang(&[Job::Guard; 1]);
            let mut dead = 0;
            for _ in 0..1000 {
                let mut m = g.crew[0].clone();
                (m.hurt, m.follows, m.vest) = (0, true, vest);
                g.crew = vec![m.clone()];
                match g.fell(0)[..] {
                    [News::Fell(n)] => assert_eq!((n, g.crew[0].hurt, g.crew[0].follows, g.crew[0].is_well()), (m.call(), HURT, false, false)),
                    [News::Died(n)] => {
                        assert_eq!((n, g.crew.len()), (m.call(), 0));
                        g.crew = vec![m];
                        dead += 1;
                    }
                    ref other => panic!("{other:?}"),
                }
            }
            dead
        };
        assert!((100..200).contains(&run(false)) && (20..60).contains(&run(true)), "{} {}", run(false), run(true));
    }

    #[test]
    fn only_four_follow_and_they_do_not_work() {
        let mut g = gang(&[Job::Gather; 6]);
        g.crew[5].weapon = Some(9);
        g.order(Order::Follow);
        assert_eq!((g.followers(), g.crew[5].follows, g.working(Job::Gather)), (4, true, 2));
        (g.crew[5].hurt, g.crew[5].follows) = (HURT, false);
        assert!(!g.crew[5].follows && !g.follow(5, true));
        g.order(Order::Back);
        assert_eq!((g.followers(), g.working(Job::Gather)), (0, 5));
        g.order(Order::All(Job::Sell));
        assert_eq!(g.working(Job::Sell), 5);
    }

    #[test]
    fn candidates_are_all_different() {
        let mut g = gang(&[]);
        g.owners = [OURS; 40];
        while g.crew.len() < g.crew_max() {
            let mut three: Vec<Candidate> = Vec::new();
            for _ in 0..3 {
                let c = g.candidate(&three);
                three.push(c);
            }
            assert!(three.iter().all(|c| (550..=1_500).contains(&c.price)), "{three:?}");
            assert!((0..3).all(|i| (0..i).all(|j| three[i].member.look != three[j].member.look)));
            assert!(g.hire(three.remove(0)));
        }
        let mut names: Vec<&str> = g.crew.iter().map(Member::call).collect();
        names.sort();
        names.dedup();
        assert_eq!((names.len(), g.crew.len()), (CREW_MAX, CREW_MAX));
        let c = g.candidate(&[]);
        assert!(!g.hire(c));
    }

    #[test]
    fn a_product_needs_territories() {
        let mut g = gang(&[]);
        assert!(g.can_make(0) && !g.can_make(1));
        g.owners[..4].fill(OURS);
        g.makes = 2;
        g.check_makes();
        assert_eq!(g.makes, 2);
        g.owners[0] = 1;
        g.check_makes();
        assert_eq!(g.makes, 1);
        assert_eq!((clean_name("  Os   Caras\u{7}| do Sul muito longo "), clean_name("|=")), ("Os Caras do Sul mu".into(), String::new()));
    }
}
