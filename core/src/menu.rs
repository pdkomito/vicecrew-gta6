//! The screens: what each page shows, what each row does and what the plugin has to do in the world. A page is made
//! once, as a `View`, and painted either on the phone's glass or on the whole screen.

use crate::data::*;
use crate::districts::district;
use crate::gang::*;
use crate::keypad::{Keypad, Then, Tried, ENTER, ERASE};
use crate::lamps::LAMPS;
use crate::lang::{capital, lang, n, place, plural, t};
use crate::news::{dollars, job_does, job_name, Line, News, KEEPS};
use crate::places::PLACES;
use crate::{tf, turf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoMoney,
    /// Another payment is still in progress.
    Busy,
}

/// The player's own money.
pub trait Wallet {
    fn balance(&mut self) -> Option<i64>;
    fn charge(&mut self, value: i64) -> Result<(), Refusal>;
    fn receive(&mut self, value: i64) -> Result<(), Refusal>;
}

/// What the player has, in the wallet and in BuckMe. Empty is what the game did not answer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Balances {
    pub wallet: Option<i64>,
    pub buckme: Option<i64>,
}

impl Balances {
    /// The most a single payment can be.
    pub fn most(&self) -> i64 {
        self.wallet.unwrap_or(0).max(self.buckme.unwrap_or(0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Screen {
    // On the phone.
    Start,
    Name,
    Home,
    Group,
    Crew,
    Member(u8),
    Gun(u8),
    Business,
    Cash,
    Stash,
    Gangs,
    Rival(u8),
    Shop,
    ShopGuns,
    ShopRides,
    ShopBase,
    Garage,
    Vehicle(u8),
    Base,
    /// The furniture of the headquarters, and where each piece goes.
    Furniture,
    /// The keypads of the headquarters, and one of them.
    Doors,
    Door(u8),
    // On the whole screen.
    Places,
    Place(u8),
    /// Next to a piece of furniture: what is kept in it, and nothing else.
    Piece(Thing),
    /// Talking to someone of the crew.
    Talk(u8),
    /// The guns for this person, in the same way as talking to them.
    TalkGun(u8),
    /// Right in front of the keypad of this door.
    Keypad(u8),
}

impl Screen {
    pub fn on_phone(self) -> bool {
        !matches!(self, Screen::Places | Screen::Place(_) | Screen::Piece(_) | Screen::Talk(_) | Screen::TalkGun(_) | Screen::Keypad(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    TabLeft,
    TabRight,
    /// The two extra keys: on the page of the places, the photo.
    Alt,
    Extra,
    Accept,
    Back,
}

/// What the plugin has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Close,
    /// Puts the phone away and opens this on the whole screen.
    Full(Screen),
    Way([f32; 3]),
    /// The player chooses where this goes and then, if it says so, the others that still have no place.
    Place(Thing, bool),
    Attack(u8),
    /// Looks for people who would join.
    Scout,
    /// The vehicle leaves the headquarters.
    Drives(Owned),
    GiveGun(u8),
    /// A medkit used on the player: it already left the box.
    Bandage,
    /// The gang exists now: the group can be made.
    Founded,
    /// The name changed.
    Renamed,
    /// An order given in the group, already followed.
    Ordered(Order),
    /// A place that is not of the gang anymore.
    Left(u8),
    /// There is no gang anymore: it starts from the beginning.
    Disbanded,
    /// A keypad on the door next to the player.
    Fit,
    /// The code of this door was right, and this is what it was for.
    Typed(u8, Then),
    /// A wrong code, one time too many: the keypad of this door shocks who is typing.
    Shock(u8),
    /// This door opens for whoever goes through, without anybody at its keypad.
    Open(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Nothing,
    Go(Screen),
    Full(Screen),
    Found,
    Key(char),
    Space,
    Erase,
    SaveName,
    Color,
    Makes,
    Job(u8),
    Arm(u8, Option<u8>),
    Vest(u8),
    Follow(u8),
    Heal(u8),
    Fire(u8),
    Disband,
    Order(Order),
    Scout,
    Gift(u8),
    Deal(u8),
    BreakDeal(u8),
    BuyMaterial,
    BuyGun(u8),
    BuyVest,
    BuyMedkit,
    BuyRide(u8),
    BuyShelf,
    BuyBench,
    SellAll,
    Park(u8),
    Way([f32; 3]),
    SellRide(u8),
    GateHere,
    Put(Thing),
    PutAll,
    PutCash(i64),
    TakeCash(i64),
    BuyPlace(u8),
    Attack(u8),
    MakeHq(u8),
    /// The place stops being of the gang.
    Leave(u8),
    TakeGun(u8),
    Bandage,
    /// A keypad on the door next to the player.
    Fit,
    /// Opens it once.
    OpenDoor(u8),
    /// Kept open, or kept closed.
    Door(u8),
    /// The side that asks for the code becomes the other one.
    Turn(u8),
    RemoveDoor(u8),
    ForgetCode,
    /// The lights of the place, on or off.
    Lights(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub text: String,
    pub value: String,
    /// A second line on the phone; the sentence at the foot of the whole screen.
    pub note: String,
    /// Why it cannot be pressed now.
    pub why: Option<String>,
    pub act: Act,
    /// Left and right change it.
    pub adjusts: bool,
    pub color: Option<Rgb>,
    /// What the row is about, in a picture.
    pub art: Option<Art>,
}

impl Row {
    fn new(text: impl Into<String>, act: Act) -> Self {
        Row { text: text.into(), value: String::new(), note: String::new(), why: None, act, adjusts: false, color: None, art: None }
    }
    fn value(self, value: impl Into<String>) -> Self {
        Row { value: value.into(), ..self }
    }
    fn note(self, note: impl Into<String>) -> Self {
        Row { note: note.into(), ..self }
    }
    /// Locked for the first of these reasons that is true.
    fn unless(self, locked: bool, why: impl Into<String>) -> Self {
        if locked && self.why.is_none() { Row { why: Some(why.into()), ..self } } else { self }
    }
    fn adjusts(self) -> Self {
        Row { adjusts: true, ..self }
    }
    fn color(self, color: Rgb) -> Self {
        self.tinted(Some(color))
    }
    fn tinted(self, color: Option<Rgb>) -> Self {
        Row { color, ..self }
    }
    fn art(self, art: Art) -> Self {
        Row { art: Some(art), ..self }
    }
    pub fn can(&self) -> bool {
        self.why.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// The color of the gang.
    Ours,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// The top of the first page: the name of the gang and its cash.
    Hero { name: String, cash: String, under: String },
    /// What the page is about, on the phone.
    Picture(Art),
    Measure { name: String, value: String, tone: Tone, bar: Option<f32> },
    Note(String),
    Alert(String),
    Said { line: Line, ours: bool },
}

fn measure(name: &str, value: impl Into<String>) -> Block {
    Block::Measure { name: name.into(), value: value.into(), tone: Tone::Plain, bar: None }
}
fn bar(name: &str, value: impl Into<String>, part: f32) -> Block {
    Block::Measure { name: name.into(), value: value.into(), tone: Tone::Plain, bar: Some(part.clamp(0.0, 1.0)) }
}
fn toned(b: Block, tone: Tone) -> Block {
    match b {
        Block::Measure { name, value, bar, .. } => Block::Measure { name, value, tone, bar },
        b => b,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// On the whole screen, what comes before the title.
    pub path: String,
    pub title: String,
    pub blocks: Vec<Block>,
    pub rows: Vec<Row>,
    pub tabs: Vec<&'static str>,
    /// Which place, and which of its three photos.
    pub photo: Option<(u8, u8)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub text: String,
    pub good: bool,
}

/// Where the player is, as the pages need it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Here {
    pub pos: [f32; 3],
    pub heading: f32,
    pub indoors: bool,
    /// Which of the gang's vehicles the player is driving.
    pub driving: Option<u8>,
    /// Something is where a vehicle would be delivered. Only looked at on the page that delivers.
    pub blocked: bool,
    /// Next to a door of the headquarters that can take a keypad.
    pub at_door: bool,
    /// On the page of a door, next to it: whether the player is on the side that asks for the code.
    pub outside: Option<bool>,
    /// Which of the ones they can be the player is, as the game numbers them.
    pub who: u32,
}

/// How far in front of the player a vehicle is delivered, in meters.
pub const DELIVERED: f32 = 5.0;

pub const NO_MONEY: &str = n("Not enough money");
const BUSY: &str = n("Payment in progress. Try again");
const PRESS_AGAIN: &str = n("Press again to confirm");
/// Wrong codes in a row until the keypad gives a shock.
const WRONG_MAX: u8 = 3;
const MATERIAL_LOT: u32 = 20;
const MATERIAL_PRICE: i64 = 12;
/// Seconds a message stays.
const MESSAGE: f32 = 4.0;
/// The keyboard of the name: five lines of ten letters, then these.
pub const KEY_SPACE: usize = 50;
pub const KEY_ERASE: usize = 51;
pub const KEY_SAVE: usize = 52;
const PLACE_TABS: [&str; 4] = [n("ALL"), n("FOR SALE"), n("GANGS"), n("OURS")];

#[derive(Clone, Default)]
pub struct Menu {
    /// The open pages, with the row of each.
    stack: Vec<(Screen, usize)>,
    pub message: Option<Message>,
    message_left: f32,
    /// The name being written.
    pub draft: String,
    pub balances: Balances,
    pub here: Option<Here>,
    pub chat: Vec<Line>,
    /// What was said and still has to go to the phone's own conversation.
    pub outbox: Vec<Line>,
    /// The vehicles this game does not have.
    pub lacks: [bool; RIDES.len()],
    sure: Option<Act>,
    tab: usize,
    /// The tab the list of places opens in: the one with what the player went there for.
    first_tab: usize,
    angle: u8,
    pub keypad: Keypad,
    /// Wrong codes in a row, on any keypad: leaving it does not start over.
    wrong: u8,
}

/// On the map, from above.
pub fn away(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn meters(d: f32) -> String {
    if d < 1000.0 { format!("{d:.0} m") } else { format!("{:.1} km", d / 1000.0) }
}

fn sale_price(ride: u8) -> i64 {
    RIDES[ride as usize].price * 6 / 10
}

impl Menu {
    pub fn screen(&self) -> Option<Screen> {
        self.stack.last().map(|p| p.0)
    }
    pub fn cursor(&self) -> usize {
        self.stack.last().map_or(0, |p| p.1)
    }
    pub fn tab(&self) -> usize {
        self.tab
    }

    pub fn open(&mut self, screen: Screen) {
        self.stack = vec![(screen, 0)];
        (self.message, self.sure, self.tab, self.angle) = (None, None, std::mem::take(&mut self.first_tab), 0);
    }
    /// The code of this door, and what it is for.
    pub fn open_keypad(&mut self, door: u8, then: Then) {
        self.open(Screen::Keypad(door));
        self.keypad = Keypad::new(then);
    }
    pub fn close(&mut self) {
        self.stack.clear();
        (self.message, self.sure) = (None, None);
    }
    fn go(&mut self, screen: Screen) {
        self.stack.push((screen, 0));
        (self.message, self.sure) = (None, None);
        if screen == Screen::Name {
            self.draft.clear();
        }
    }
    pub fn say(&mut self, text: impl Into<String>, good: bool) {
        self.message = Some(Message { text: text.into(), good });
        self.message_left = MESSAGE;
    }
    /// Seconds went by. True when the screen changed.
    pub fn update(&mut self, dt: f32) -> bool {
        if self.message.is_none() {
            return false;
        }
        self.message_left -= dt;
        if self.message_left > 0.0 {
            return false;
        }
        (self.message, self.sure) = (None, None);
        true
    }
    pub fn hear(&mut self, line: Line) {
        self.outbox.push(line.clone());
        self.chat.push(line);
        if self.chat.len() > KEEPS {
            self.chat.remove(0);
        }
    }

    /// The pages that no longer make sense, because someone or something of theirs is gone.
    pub fn check(&mut self, g: &Gang) {
        self.stack.retain(|(s, _)| match *s {
            Screen::Member(i) | Screen::Gun(i) | Screen::Talk(i) | Screen::TalkGun(i) => (i as usize) < g.crew.len(),
            Screen::Vehicle(i) => (i as usize) < g.rides.len(),
            Screen::Door(i) | Screen::Keypad(i) => (i as usize) < g.doors.len(),
            _ => true,
        });
        let rows = self.rows(g).len();
        if let Some((_, c)) = self.stack.last_mut() {
            *c = (*c).min(rows.saturating_sub(1));
        }
    }

    /// Someone is no longer in the gang: the others change places in the list, so no page of a person stays open.
    pub fn someone_left(&mut self, g: &Gang) {
        self.stack.retain(|(s, _)| !matches!(s, Screen::Member(_) | Screen::Gun(_) | Screen::Talk(_) | Screen::TalkGun(_)));
        self.sure = None;
        self.check(g);
    }

    /// Someone went down: whoever is hurt is not there to talk anymore.
    pub fn someone_fell(&mut self, g: &Gang) {
        let is_there = |i: u8| g.crew.get(i as usize).is_some_and(|m| m.is_well());
        self.stack.retain(|(s, _)| !matches!(s, Screen::Talk(i) | Screen::TalkGun(i) if !is_there(*i)));
        self.check(g);
    }

    // Pages ------------------------------------------------------------------------------------------------------------

    pub fn rows(&self, g: &Gang) -> Vec<Row> {
        self.view(g).rows
    }

    /// Whether the gang and the player together can pay, and how it is split.
    fn pays(&self, g: &Gang, price: i64) -> (bool, String) {
        let rest = price - g.cash.clamp(0, price);
        let unknown = self.balances == Balances::default();
        let note = match rest {
            0 => t("Paid with the gang's cash").to_string(),
            r if r == price => t("You pay: the gang has no cash").into(),
            r => tf!("The gang pays {part} and you pay {rest}", part = dollars(price - r), rest = dollars(r)),
        };
        (rest == 0 || unknown || rest <= self.balances.most(), note)
    }
    fn for_sale(&self, g: &Gang, text: impl Into<String>, price: i64, act: Act) -> Row {
        let (can, note) = self.pays(g, price);
        // What cannot be bought anymore has no price.
        let price = if price > 0 { dollars(price) } else { String::new() };
        Row::new(text, act).value(price).note(note).unless(!can, t(NO_MONEY))
    }

    pub fn view(&self, g: &Gang) -> View {
        let Some(screen) = self.screen() else { return View::default() };
        match screen {
            Screen::Start => self.start(g),
            Screen::Name => self.name(g),
            Screen::Home => self.home(g),
            Screen::Group => self.group(g),
            Screen::Crew => self.crew(g),
            Screen::Member(i) | Screen::Talk(i) => self.member(g, i, screen),
            Screen::Gun(i) | Screen::TalkGun(i) => self.guns_for(g, i, screen),
            Screen::Business => self.business(g),
            Screen::Cash => self.cash(g),
            Screen::Stash => self.stash(g),
            Screen::Gangs => self.gangs(g),
            Screen::Rival(f) => self.rival(g, f),
            Screen::Shop => self.shop(g),
            Screen::ShopGuns => self.shop_guns(g),
            Screen::ShopRides => self.shop_rides(g),
            Screen::ShopBase => self.shop_base(g),
            Screen::Garage => self.garage(g),
            Screen::Vehicle(i) => self.vehicle(g, i),
            Screen::Base => self.base(g),
            Screen::Furniture => self.furniture(g),
            Screen::Doors => self.doors(g),
            Screen::Door(i) => self.door(g, i),
            Screen::Keypad(_) => View { title: if g.code.is_none() { t("Choose the code") } else { t("Type the code") }.into(), ..Default::default() },
            Screen::Places => self.places(g),
            Screen::Place(i) => self.place(g, i),
            Screen::Piece(thing) => self.piece(g, thing),
        }
    }

    fn start(&self, g: &Gang) -> View {
        View {
            title: t("New gang").into(),
            blocks: vec![Block::Note(t("Give your gang a name and a color. After that, choose the headquarters and call people.").into())],
            rows: vec![
                Row::new(t("Name"), Act::Go(Screen::Name)).value(if g.name.is_empty() { t("Choose") } else { &g.name }),
                Row::new(t("Color"), Act::Color).value(t(COLORS[g.color as usize].0)).adjusts().color(g.rgb()),
                Row::new(t("Start the gang"), Act::Found).unless(g.name.is_empty(), t("Choose a name first")),
            ],
            ..Default::default()
        }
    }

    fn name(&self, _: &Gang) -> View {
        let letters = lang().keyboard().into_iter().flat_map(|l| l.chars()).map(|c| {
            // Capital at the start of each word.
            let c = if self.draft.chars().last().is_none_or(|l| l == ' ') { capital(c) } else { c };
            Row::new(c, Act::Key(c))
        });
        let mut rows: Vec<Row> = letters.collect();
        rows.push(Row::new(t("Space"), Act::Space));
        rows.push(Row::new(t("Erase"), Act::Erase));
        rows.push(Row::new(t("Save"), Act::SaveName).unless(clean_name(&self.draft).is_empty(), t("Write a name first")));
        View { title: t("Name").into(), rows, ..Default::default() }
    }

    fn home(&self, g: &Gang) -> View {
        let r = g.today;
        let mut blocks = vec![Block::Hero {
            name: g.call().into(),
            cash: dollars(g.cash),
            under: tf!("{income} today · wages {wages}", income = format!("+{}", dollars(r.income + r.turf)), wages = dollars(g.wages())),
        }];
        if let Some(a) = g.attack {
            let (gang, spot) = (FACTIONS[a.by as usize].title(), PLACES[a.place as usize].title());
            blocks.push(Block::Alert(if a.here {
                tf!("Under attack by {gang}: {place}", gang = gang, place = spot)
            } else {
                tf!("{gang} will attack {place} in {minutes} game min", gang = gang, place = spot, minutes = a.left)
            }));
        } else if g.hq.is_none() {
            blocks.push(Block::Alert(t("The gang needs a headquarters. Choose one in Headquarters.").into()));
        } else if g.placed().next().is_none() {
            blocks.push(Block::Alert(t("Go to the headquarters and place the furniture, in Headquarters.").into()));
        } else if let Some(why) = [Job::Gather, Job::Make, Job::Sell].into_iter().filter(|j| g.working(*j) > 0).find_map(|j| g.lacks_for(j)) {
            blocks.push(Block::Alert(why.into()));
        }
        let hurt = g.crew.iter().filter(|m| !m.is_well()).count();
        let crew = format!("{} / {}", g.crew.len(), g.crew_max());
        View {
            title: g.call().into(),
            blocks,
            rows: vec![
                Row::new(t("Group"), Act::Go(Screen::Group)).value(self.chat.last().map_or(String::new(), |l| l.who.clone())),
                Row::new(t("Crew"), Act::Go(Screen::Crew)).value(if hurt > 0 { format!("{crew} · {}", plural("{n} hurt|{n} hurt", hurt)) } else { crew }),
                Row::new(t("Business"), Act::Go(Screen::Business)).value(t(GOODS[g.makes as usize].name)),
                Row::new(t("Stash"), Act::Go(Screen::Stash)).value(format!("{} / {}", g.goods(), g.room())),
                Row::new(t("Territories"), Act::Full(Screen::Places)).value(format!("{} / 40", g.turf())),
                Row::new(t("Gangs"), Act::Go(Screen::Gangs)).value({
                    let n = (0..8).filter(|f| g.is_hostile(*f)).count();
                    if n > 0 { plural("{n} hostile|{n} hostile", n) } else { String::new() }
                }),
                Row::new(t("Shop"), Act::Go(Screen::Shop)),
                Row::new(t("Vehicles"), Act::Go(Screen::Garage)).value(format!("{} / {RIDES_MAX}", g.rides.len())),
                Row::new(t("Headquarters"), Act::Go(Screen::Base)).value(g.place_name()),
            ],
            ..Default::default()
        }
    }

    fn group(&self, g: &Gang) -> View {
        let mut blocks: Vec<Block> = self.chat.iter().rev().take(4).rev().map(|l| Block::Said { ours: l.who.is_empty(), line: l.clone() }).collect();
        if blocks.is_empty() {
            blocks.push(Block::Note(t("The messages of the gang show up here. The orders below go to everyone.").into()));
        }
        let rows = Order::ALL.map(|o| Row::new(o.text(), Act::Order(o)).unless(g.crew.is_empty(), t("There is nobody in the gang yet.")));
        View { title: t("Group").into(), blocks, rows: rows.into(), ..Default::default() }
    }

    /// What someone is doing, in two words.
    fn doing(m: &Member) -> String {
        if m.hurt > 0 {
            tf!("Hurt · {hours} h", hours = m.hurt.div_ceil(60))
        } else if m.follows {
            t("With you").into()
        } else {
            job_name(m.job).into()
        }
    }

    fn crew(&self, g: &Gang) -> View {
        let max = g.crew_max();
        let scout = Row::new(t("Find people"), Act::Scout)
            .note(t("People who would join show up near you, on the map"))
            .unless(g.crew.len() >= max, t("The gang is full. Each territory makes room for 2 more"))
            .unless(self.here.is_some_and(|h| h.indoors), t("Go outside first"));
        let rows = std::iter::once(scout).chain(g.crew.iter().enumerate().map(|(i, m)| {
            Row::new(m.call(), Act::Go(Screen::Member(i as u8))).value(Self::doing(m)).note(tf!("Level {level} · {weapon}", level = m.level(), weapon = weapon_name(m.weapon)))
        })).collect();
        let blocks = vec![measure(t("Crew"), format!("{} / {max}", g.crew.len())), measure(t("Wages per day"), dollars(g.wages()))];
        View { title: t("Crew").into(), blocks, rows, ..Default::default() }
    }

    fn member(&self, g: &Gang, i: u8, screen: Screen) -> View {
        let Some(m) = g.crew.get(i as usize) else { return View::default() };
        let loyal = m.loyalty as f32 / 100.0;
        let blocks = vec![
            toned(measure(t("Now"), Self::doing(m)), if m.hurt > 0 { Tone::Bad } else { Tone::Ours }),
            bar(t("Level"), m.level().to_string(), if m.level() >= 5 { 1.0 } else { m.progress() }),
            toned(bar(t("Loyalty"), format!("{}%", m.loyalty), loyal), if loyal < 0.35 { Tone::Bad } else { Tone::Plain }),
            measure(t("Wage per day"), dollars(m.wage())),
            measure(t("Weapon"), weapon_name(m.weapon)),
        ];
        let mut rows = vec![Row::new(t("Job"), Act::Job(i)).value(job_name(m.job)).adjusts().note(g.lacks_for(m.job).unwrap_or_else(|| job_does(m.job)))];
        let comes = Row::new(t("Comes with you"), Act::Follow(i)).adjusts().note(t("On foot, in your vehicle and in a fight"));
        rows.push(if m.follows {
            comes.value(t("Yes"))
        } else {
            comes.value(t("No")).unless(m.hurt > 0, t("Hurt people cannot do this")).unless(g.followers() >= FOLLOWERS, t("Four people already go with you"))
        });
        let on_phone = screen.on_phone();
        let none = !on_phone && m.weapon.is_none() && g.stock.guns.iter().all(|n| *n == 0);
        rows.push(Row::new(t("Weapon"), Act::Go(if on_phone { Screen::Gun(i) } else { Screen::TalkGun(i) })).value(weapon_name(m.weapon)).unless(none, t("There is no weapon in the stash")));
        rows.push(if m.vest {
            Row::new(t("Take the vest back"), Act::Vest(i))
        } else {
            Row::new(t("Give a vest"), Act::Vest(i)).value(format!("{}", g.stock.vests)).unless(g.stock.vests == 0, t("There is no vest in the stash"))
        });
        if m.hurt > 0 {
            rows.insert(0, Row::new(t("Use a medkit"), Act::Heal(i)).value(format!("{}", g.stock.medkits)).unless(g.stock.medkits == 0, t("There is no medkit in the stash")));
        }
        rows.push(Row::new(t("Send away"), Act::Fire(i)));
        let path = if on_phone { String::new() } else { g.call().to_uppercase() };
        View { path, title: m.call().into(), blocks, rows, ..Default::default() }
    }

    fn guns_for(&self, g: &Gang, i: u8, screen: Screen) -> View {
        let Some(m) = g.crew.get(i as usize) else { return View::default() };
        // What the player came for is a gun: the best one is where the cursor starts.
        let mut rows: Vec<Row> = (0..WEAPONS.len()).rev().filter(|w| g.stock.guns[*w] > 0).map(|w| {
            Row::new(t(WEAPONS[w].name), Act::Arm(i, Some(w as u8))).value(format!("× {}", g.stock.guns[w])).art(WEAPONS[w].art)
        }).collect();
        rows.push(Row::new(t("No weapon"), Act::Arm(i, None)).unless(m.weapon.is_none(), t("Already without a weapon")));
        // The shop is an app: only on the phone.
        let path = if screen.on_phone() {
            rows.push(Row::new(t("Buy weapons"), Act::Go(Screen::ShopGuns)));
            String::new()
        } else {
            g.call().to_uppercase()
        };
        View { path, title: m.call().into(), blocks: vec![measure(t("Weapon"), weapon_name(m.weapon))], rows, ..Default::default() }
    }

    fn business(&self, g: &Gang) -> View {
        let blocks = vec![
            Self::pace_of(g, Job::Gather),
            Self::pace_of(g, Job::Make),
            Self::pace_of(g, Job::Sell),
            measure(t("Territories per day"), dollars(g.turf() as i64 * TURF_PER_HOUR * 24)),
            toned(measure(t("Wages per day"), dollars(g.wages())), if g.wages() > g.cash { Tone::Bad } else { Tone::Plain }),
        ];
        let rows = vec![Self::product_row(g), self.material_row(g), Self::sell_all_row(g), Row::new(t("Gang's cash"), Act::Go(Screen::Cash)).value(dollars(g.cash))];
        View { title: t("Business").into(), blocks, rows, ..Default::default() }
    }
    fn pace_of(g: &Gang, job: Job) -> Block {
        let (i, name) = match job {
            Job::Gather => (0, t("Gathering")),
            Job::Make => (1, t("Making")),
            _ => (2, t("Selling")),
        };
        measure(name, format!("{:.0} / h · {}", g.paces()[i], plural("{n} person|{n} people", g.working(job))))
    }
    fn product_row(g: &Gang) -> Row {
        let good = &GOODS[g.makes as usize];
        Row::new(t("Product"), Act::Makes).value(t(good.name)).art(good.art).adjusts().note(match (1..3).find(|i| !g.can_make(*i)) {
            Some(i) => tf!("{product} needs {n} territories", product = t(GOODS[i].name), n = GOODS[i].turf),
            None => tf!("{price} each on the street", price = dollars(good.price)),
        })
    }
    fn material_row(&self, g: &Gang) -> Row {
        let lot = MATERIAL_LOT.min(g.room().saturating_sub(g.stock.material));
        self.for_sale(g, tf!("Buy {n} of material", n = if lot == 0 { MATERIAL_LOT } else { lot }), lot as i64 * MATERIAL_PRICE, Act::BuyMaterial).art(MATERIAL_ART)
            .unless(lot == 0, t("The drums are full of material"))
    }
    fn sell_all_row(g: &Gang) -> Row {
        let bulk = g.worth() * 8 / 10;
        Row::new(t("Sell it all to a partner"), Act::SellAll).value(if bulk > 0 { dollars(bulk) } else { String::new() }).note(t("Right away, for 80% of the street price"))
            .unless(!g.partners.contains(&true), t("No gang is your partner yet")).unless(g.goods() == 0, t("There is no product"))
    }

    fn cash_rows(&self, g: &Gang) -> Vec<Row> {
        let mut rows = Vec::new();
        for v in [1_000, 10_000, 50_000] {
            let known = self.balances != Balances::default();
            rows.push(Row::new(tf!("Put in {value}", value = dollars(v)), Act::PutCash(v)).unless(known && self.balances.most() < v, t(NO_MONEY)));
        }
        for v in [1_000, 10_000] {
            rows.push(Row::new(tf!("Take out {value}", value = dollars(v)), Act::TakeCash(v)).unless(g.cash < v, t("The gang does not have that much")));
        }
        rows.push(Row::new(t("Take everything out"), Act::TakeCash(g.cash)).value(dollars(g.cash)).unless(g.cash <= 0, t("The gang has no cash")));
        rows
    }
    fn money(&self, g: &Gang) -> Vec<Block> {
        let mut blocks = vec![toned(measure(t("Gang's cash"), dollars(g.cash)), Tone::Ours)];
        if let Some(v) = self.balances.wallet {
            blocks.push(measure(t("Your wallet"), dollars(v)));
        }
        if let Some(v) = self.balances.buckme {
            blocks.push(measure("BuckMe", dollars(v)));
        }
        blocks.push(measure(t("Wages per day"), dollars(g.wages())));
        blocks
    }
    fn cash(&self, g: &Gang) -> View {
        View { title: t("Gang's cash").into(), blocks: self.money(g), rows: self.cash_rows(g), ..Default::default() }
    }

    fn room_blocks(g: &Gang) -> [Block; 2] {
        let room = g.room();
        let one = |name: &str, v: u32| bar(name, format!("{v} / {room}"), v as f32 / room as f32);
        [one(t("Material"), g.stock.material), one(t("Product"), g.goods())]
    }
    /// Everything the gang keeps, each thing with its picture.
    fn stash(&self, g: &Gang) -> View {
        let s = &g.stock;
        let mut rows = vec![Row::new(t("Material"), Act::Go(Screen::Business)).value(s.material.to_string()).note(t("What product is made of")).art(MATERIAL_ART)];
        rows.extend((0..3).filter(|i| s.goods[*i] > 0 || *i == g.makes as usize).map(|i| {
            let value = dollars(s.goods[i] as i64 * GOODS[i].price);
            Row::new(t(GOODS[i].name), Act::Go(Screen::Business)).value(s.goods[i].to_string()).note(tf!("{value} on the street", value = value)).art(GOODS[i].art)
        }));
        rows.extend((0..WEAPONS.len()).rev().filter(|w| s.guns[*w] > 0).map(|w| {
            Row::new(t(WEAPONS[w].name), Act::Go(Screen::ShopGuns)).value(format!("× {}", s.guns[w])).note(t("Give it to someone in Crew, or take it at the gun locker")).art(WEAPONS[w].art)
        }));
        if s.vests > 0 {
            rows.push(Row::new(t("Vest"), Act::Go(Screen::ShopGuns)).value(format!("× {}", s.vests)).note(t("Give it to someone in Crew")).art(VEST_ART));
        }
        if s.medkits > 0 {
            rows.push(Row::new(t("Medkit"), Act::Go(Screen::ShopGuns)).value(format!("× {}", s.medkits)).note(t("Heals someone who is hurt, in Crew")).art(MEDKIT_ART));
        }
        rows.push(Row::new(t("Weapons and gear"), Act::Go(Screen::ShopGuns)));
        rows.push(Row::new(t("More room"), Act::Go(Screen::ShopBase)));
        View { title: t("Stash").into(), blocks: Self::room_blocks(g).into(), rows, ..Default::default() }
    }

    pub(crate) fn standing(g: &Gang, f: u8) -> (&'static str, Tone) {
        let r = g.relations[f as usize];
        if g.of(f) == 0 {
            (t("Finished"), Tone::Plain)
        } else if g.partners[f as usize] {
            (t("Partner"), Tone::Good)
        } else if r <= HOSTILE {
            (t("Hostile"), Tone::Bad)
        } else if r >= FRIENDLY {
            (t("Friendly"), Tone::Good)
        } else {
            (t("Neutral"), Tone::Plain)
        }
    }
    fn gangs(&self, g: &Gang) -> View {
        let rows = (0..8u8).map(|f| {
            Row::new(FACTIONS[f as usize].title(), Act::Go(Screen::Rival(f))).value(Self::standing(g, f).0).color(FACTIONS[f as usize].color).art(FACTIONS[f as usize].art)
        });
        View { title: t("Gangs").into(), rows: rows.collect(), ..Default::default() }
    }
    fn rival(&self, g: &Gang, f: u8) -> View {
        let (gang, r, partner) = (&FACTIONS[f as usize], g.relations[f as usize], g.partners[f as usize]);
        let (standing, tone) = Self::standing(g, f);
        let foes: Vec<String> = gang.foes.iter().map(|i| FACTIONS[*i as usize].title()).collect();
        let blocks = vec![
            Block::Picture(gang.art),
            toned(bar(standing, if r == 0 { "0".into() } else { format!("{r:+}") }, (r + 100) as f32 / 200.0), tone),
            measure(t("Places"), g.of(f).to_string()),
            measure(t("Enemies"), foes.join(" · ")),
        ];
        let gone = (g.of(f) == 0, t("This gang is finished"));
        let mut rows = vec![self.for_sale(g, t("Send a gift"), GIFT, Act::Gift(f)).note(tf!("+{n} in the relation, once a day", n = GIFT_GOOD))
            .unless(gone.0, gone.1).unless(g.gifted[f as usize], t("Already sent today"))];
        rows.push(if partner {
            Row::new(t("End the partnership"), Act::BreakDeal(f))
        } else {
            self.for_sale(g, t("Offer a partnership"), DEAL, Act::Deal(f)).note(t("They stop attacking and the street pays 10% more"))
                .unless(gone.0, gone.1).unless(r < FRIENDLY, tf!("Needs a relation of {n}", n = FRIENDLY))
        });
        rows.push(Row::new(t("See the places"), Act::Full(Screen::Places)));
        View { title: gang.title(), blocks, rows, ..Default::default() }
    }

    fn shop(&self, g: &Gang) -> View {
        let rows = vec![
            Row::new(t("Weapons and gear"), Act::Go(Screen::ShopGuns)),
            Row::new(t("Cars, vans and motorcycles"), Act::Go(Screen::ShopRides)).value(format!("{} / {RIDES_MAX}", g.rides.len())),
            Row::new(t("For the headquarters"), Act::Go(Screen::ShopBase)),
        ];
        View { title: t("Shop").into(), blocks: vec![Block::Note(t("Everything here is bought in the gang's name. What the gang's cash does not cover, you pay.").into()), toned(measure(t("Gang's cash"), dollars(g.cash)), Tone::Ours)], rows, ..Default::default() }
    }
    fn shop_guns(&self, g: &Gang) -> View {
        let has = |n: u32| tf!("{n} in the stash", n = n);
        let mut rows = vec![
            self.for_sale(g, t("Vest"), VEST_PRICE, Act::BuyVest).note(has(g.stock.vests as u32)).art(VEST_ART),
            self.for_sale(g, t("Medkit"), MEDKIT_PRICE, Act::BuyMedkit).note(has(g.stock.medkits as u32)).art(MEDKIT_ART),
        ];
        rows.extend(WEAPONS.iter().enumerate().map(|(i, w)| self.for_sale(g, t(w.name), w.price, Act::BuyGun(i as u8)).note(has(g.stock.guns[i] as u32)).art(w.art)));
        View { title: t("Weapons and gear").into(), blocks: vec![toned(measure(t("Gang's cash"), dollars(g.cash)), Tone::Ours)], rows, ..Default::default() }
    }
    fn shop_rides(&self, g: &Gang) -> View {
        let rows = RIDES.iter().enumerate().filter(|(i, _)| !self.lacks[*i]).map(|(i, r)| {
            self.for_sale(g, r.name, r.price, Act::BuyRide(i as u8)).art(r.art).note(match r.kind {
                Kind::Car => t("Car"),
                Kind::Van => t("Van: gathers 20% more"),
                Kind::Bike => t("Motorcycle: sells 10% more"),
            }).unless(g.rides.len() >= RIDES_MAX, t("The gang keeps six vehicles at most"))
        });
        View { title: t("Vehicles").into(), blocks: vec![toned(measure(t("Gang's cash"), dollars(g.cash)), Tone::Ours)], rows: rows.collect(), ..Default::default() }
    }
    fn shelf_row(&self, g: &Gang) -> Row {
        let price = SHELF_PRICES.get(g.shelves as usize - 1).copied();
        self.for_sale(g, t("Another shelf"), price.unwrap_or(0), Act::BuyShelf).note(tf!("{n} more of material and of product", n = PER_SHELF)).unless(price.is_none(), t("There are already four"))
    }
    fn bench_row(&self, g: &Gang) -> Row {
        self.for_sale(g, t("Another workbench"), BENCH_PRICE, Act::BuyBench).note(t("Two more people can make product")).unless(g.benches >= 2, t("There are already two"))
    }
    fn shop_base(&self, g: &Gang) -> View {
        let rows = vec![self.shelf_row(g), self.bench_row(g)];
        let blocks = vec![toned(measure(t("Gang's cash"), dollars(g.cash)), Tone::Ours), measure(t("Shelves"), format!("{} / 4", g.shelves)), measure(t("Workbenches"), format!("{} / 2", g.benches))];
        View { title: t("For the headquarters").into(), blocks, rows, ..Default::default() }
    }

    fn garage(&self, g: &Gang) -> View {
        let mut rows: Vec<Row> = g.rides.iter().enumerate().map(|(i, r)| {
            Row::new(RIDES[r.ride as usize].name, Act::Go(Screen::Vehicle(i as u8))).art(RIDES[r.ride as usize].art).value(match (r.spot, self.here) {
                (None, _) => t("To be delivered").into(),
                (Some(s), Some(h)) => meters(away([s.x, s.y, s.z], h.pos)),
                _ => String::new(),
            })
        }).collect();
        rows.push(Row::new(t("Buy a vehicle"), Act::Go(Screen::ShopRides)));
        let blocks = vec![measure(t("Vehicles"), format!("{} / {RIDES_MAX}", g.rides.len()))];
        View { title: t("Vehicles").into(), blocks, rows, ..Default::default() }
    }
    fn vehicle(&self, g: &Gang, i: u8) -> View {
        let Some(o) = g.rides.get(i as usize) else { return View::default() };
        let r = &RIDES[o.ride as usize];
        let inside = self.here.is_none_or(|h| h.indoors);
        let not_ours = !self.here.is_some_and(|h| turf::is_ours(g, h.pos));
        let blocks = vec![
            Block::Picture(r.art),
            measure(t("Status"), if o.spot.is_some() { t("Parked") } else { t("To be delivered") }),
            measure(t("Where"), o.spot.map_or("—".into(), |s| place(district(s.x, s.y)))),
        ];
        let mut rows = vec![match o.spot {
            None => Row::new(t("Deliver here"), Act::Park(i)).note(t("In front of you, facing where you face")).unless(not_ours, t("Only inside a territory of the gang")).unless(inside, t("Go outside first"))
                .unless(self.here.is_some_and(|h| h.blocked), t("No room there. Face an open spot")),
            Some(_) => Row::new(t("This is its place now"), Act::Park(i)).note(t("Park it first, then choose this inside it")).unless(not_ours, t("Only inside a territory of the gang")).unless(inside, t("Go outside first"))
                .unless(!self.here.is_some_and(|h| h.driving == Some(i)), t("Be at the wheel of it")),
        }];
        if let Some(s) = o.spot {
            rows.push(Row::new(t("Show the way"), Act::Way([s.x, s.y, s.z])));
        }
        rows.push(Row::new(t("Sell"), Act::SellRide(i)).value(dollars(sale_price(o.ride))));
        View { title: r.name.into(), blocks, rows, ..Default::default() }
    }

    fn at_hq(&self, g: &Gang) -> bool {
        self.here.is_some_and(|h| turf::of_hq(g).is_some_and(|a| a.holds(h.pos)))
    }
    fn base(&self, g: &Gang) -> View {
        let near = self.at_hq(g);
        let far = (g.hq.is_none(), t("Choose the headquarters first"));
        let away_now = (!near, t("Go inside the headquarters' territory first"));
        let blocks = vec![
            toned(measure(t("Place"), g.place_name()), Tone::Ours),
            measure(t("District"), g.hq.map_or("—".into(), |h| place(district(h.pos[0], h.pos[1])))),
        ];
        let mut rows = vec![
            Row::new(t("Choose the place"), Act::Full(Screen::Places)).note(t("The 40 places on the map, with photos")),
            Row::new(t("Furniture"), Act::Go(Screen::Furniture)).value(format!("{} / {}", g.placed().count(), g.furniture().count())).note(t("Each thing the gang keeps has its own")).unless(far.0, far.1),
            Row::new(t("Guards stay where I am"), Act::GateHere).value(Self::placed(g.gate)).unless(far.0, far.1).unless(away_now.0, away_now.1),
            Row::new(t("Doors"), Act::Go(Screen::Doors)).value(match self.doors_here(g).count() {
                0 => t("No keypad").into(),
                n => plural("{n} keypad|{n} keypads", n),
            }).unless(far.0, far.1),
            Row::new(t("Name"), Act::Go(Screen::Name)).value(g.call()),
            Row::new(t("Color"), Act::Color).value(t(COLORS[g.color as usize].0)).adjusts().color(g.rgb()),
        ];
        rows.extend(self.place_here(g).and_then(|i| Self::lights_row(g, i)));
        rows.extend(g.hq.map(|h| Self::leave_row(g, h.place)));
        rows.push(Row::new(t("Disband the gang"), Act::Disband).note(t("Everything is lost. For when a new story begins")));
        if let Some(h) = g.hq.filter(|_| !near) {
            rows.insert(0, Row::new(t("Show the way"), Act::Way(h.pos)).value(self.here.map_or(String::new(), |me| meters(away(h.pos, me.pos)))));
        }
        View { title: t("Headquarters").into(), blocks, rows, ..Default::default() }
    }

    fn placed(s: Option<Spot>) -> &'static str {
        if s.is_some() { t("Placed") } else { t("Not placed") }
    }
    /// The pieces, all at once or one by one.
    fn furniture(&self, g: &Gang) -> View {
        let left = g.unplaced().count();
        let away_now = (!self.at_hq(g), t("Go inside the headquarters' territory first"));
        let all = Row::new(t("Place what is missing"), Act::PutAll).value(if left > 0 { plural("{n} piece|{n} pieces", left) } else { String::new() })
            .note(t("Face a wall: they go one after the other, along it")).unless(left == 0, t("Everything is in its place")).unless(away_now.0, away_now.1);
        let mut rows = vec![all];
        rows.extend(g.furniture().map(|t| Row::new(g.name_of(t), Act::Put(t)).value(Self::placed(g.spot(t))).note(t.keeps()).unless(away_now.0, away_now.1)));
        rows.push(Row::new(t("Buy more"), Act::Go(Screen::ShopBase)));
        View { title: t("Furniture").into(), blocks: vec![measure(t("Placed"), format!("{} / {}", g.placed().count(), g.furniture().count()))], rows, ..Default::default() }
    }

    fn state_of(d: &Door) -> &'static str {
        if d.open { t("Kept open") } else { t("Kept closed") }
    }
    /// The place of the gang the player is at or, anywhere else, the headquarters.
    fn place_here(&self, g: &Gang) -> Option<u8> {
        self.here.and_then(|h| turf::at(g, h.pos)).map(|i| i as u8).or(g.hq.map(|h| h.place))
    }
    /// The doors of that place, each with its number in the list of the gang.
    fn doors_here<'a>(&self, g: &'a Gang) -> impl Iterator<Item = (usize, &'a Door)> + 'a {
        let area = self.place_here(g).map(turf::of_place);
        g.doors.iter().enumerate().filter(move |(_, d)| area.is_some_and(|a| a.holds(d.pos)))
    }
    fn lights_row(g: &Gang, i: u8) -> Option<Row> {
        let has_any = !LAMPS[i as usize].groups.is_empty();
        has_any.then(|| Row::new(t("Lights"), Act::Lights(i)).value(if g.is_lit(i) { t("On") } else { t("Off") }).adjusts().note(t("The switches on its walls do the same")))
    }
    fn doors(&self, g: &Gang) -> View {
        let code = g.code.map_or_else(|| t("Not chosen yet").into(), |c| format!("{c:0CODE_LENGTH$}"));
        let mut blocks = vec![toned(measure(t("Code"), code), Tone::Ours)];
        blocks.extend(self.place_here(g).map(|i| measure(t("Place"), PLACES[i as usize].title())));
        let mut rows: Vec<Row> = self.doors_here(g).enumerate().map(|(n, (i, d))| {
            let row = Row::new(Self::called(d, n), Act::Go(Screen::Door(i as u8))).value(Self::state_of(d));
            if let Some(h) = self.here { row.note(tf!("{distance} from you", distance = meters(away(d.pos, h.pos)))) } else { row }
        }).collect();
        if rows.is_empty() {
            blocks.push(Block::Note(t("The doors to the street come with a keypad: go up to them, and they show up here.").into()));
        }
        rows.push(Row::new(t("Keypad on the door next to me"), Act::Fit).unless(rows.len() >= DOORS_EACH, t("This place already has twelve"))
            .unless(!self.here.is_some_and(|h| h.at_door), t("Stand next to a door to the street that has none")));
        rows.push(Row::new(t("Choose another code"), Act::ForgetCode).unless(g.code.is_none(), t("The next keypad you use asks for it"))
            .unless(!g.chooses_the_code(self.who()), t("Only who put the first keypad chooses the code")));
        View { title: t("Doors").into(), blocks, rows, ..Default::default() }
    }
    fn who(&self) -> u32 {
        self.here.map_or(0, |h| h.who)
    }
    fn called(d: &Door, i: usize) -> String {
        if d.is_garage() { tf!("Garage {n}", n = i + 1) } else { tf!("Door {n}", n = i + 1) }
    }
    fn door(&self, g: &Gang, i: u8) -> View {
        let Some(d) = g.doors.get(i as usize) else { return View::default() };
        let outside = self.here.and_then(|h| h.outside);
        let side = Row::new(t("On your side"), Act::Turn(i)).value(match outside {
            Some(true) => t("Asks for the code"),
            Some(false) => t("Opens without it"),
            None => "",
        });
        let rows = vec![
            Row::new(t("Open"), Act::OpenDoor(i)).note(t("Opens for whoever goes through, and closes again")),
            Row::new(t("When it closes"), Act::Door(i)).value(Self::state_of(d)).adjusts().note(t("Kept open, anyone goes through. Kept closed, it locks and opens with the code")),
            side.adjusts().note(t("The other side of the door does the opposite")).unless(outside.is_none(), t("Go up to this door")),
            Row::new(t("Show the way"), Act::Way(d.pos)),
            Row::new(t("Take the keypad off"), Act::RemoveDoor(i)).note(t("The door goes back to what it was")).unless(!d.is_of(self.who()), t("Only who put it there takes it off")),
        ];
        let blocks = vec![toned(measure(t("Now"), Self::state_of(d)), if d.open { Tone::Good } else { Tone::Ours })];
        let n = self.doors_here(g).position(|x| x.0 == i as usize).unwrap_or(i as usize);
        View { title: Self::called(d, n), blocks, rows, ..Default::default() }
    }

    // On the whole screen ----------------------------------------------------------------------------------------------

    /// The places of the open tab, from the closest to the farthest.
    fn listed(&self, g: &Gang) -> Vec<u8> {
        let mut list: Vec<u8> = (0..40u8).filter(|i| match (self.tab, g.owners[*i as usize]) {
            (1, o) => o == LOCALS,
            (2, o) => o < 8,
            (3, o) => o == OURS,
            _ => true,
        }).collect();
        if let Some(h) = self.here {
            list.sort_by(|a, b| away(PLACES[*a as usize].pos, h.pos).total_cmp(&away(PLACES[*b as usize].pos, h.pos)));
        }
        list
    }
    fn owner_blocks(&self, g: &Gang, i: u8) -> Vec<Block> {
        let (p, owner) = (&PLACES[i as usize], g.owners[i as usize]);
        let mut blocks = vec![
            toned(measure(t("Owner"), faction_name(owner, g.call())), if owner == OURS { Tone::Ours } else if owner < 8 && g.is_hostile(owner) { Tone::Bad } else { Tone::Plain }),
            measure(t("District"), place(district(p.pos[0], p.pos[1]))),
        ];
        if let Some(h) = self.here {
            blocks.push(measure(t("Distance"), meters(away(p.pos, h.pos))));
        }
        match owner {
            OURS => blocks.push(measure(t("Gives per day"), dollars(TURF_PER_HOUR * 24))),
            LOCALS => blocks.push(measure(t("Price"), dollars(p.price))),
            _ => blocks.push(bar(t("Defense"), plural("{n} person|{n} people", g.force(owner, i)), g.force(owner, i) as f32 / 16.0)),
        }
        blocks
    }
    fn places(&self, g: &Gang) -> View {
        let list = self.listed(g);
        let rows: Vec<Row> = list.iter().map(|i| {
            let (p, owner) = (&PLACES[*i as usize], g.owners[*i as usize]);
            let is_hq = g.hq.is_some_and(|h| h.place == *i);
            Row::new(p.title(), Act::Go(Screen::Place(*i))).value(match owner {
                OURS if is_hq => t("Headquarters").to_string(),
                OURS => t("Ours").into(),
                LOCALS => dollars(p.price),
                o => faction_name(o, ""),
            }).note(if is_hq { t("The headquarters of the gang").into() } else {
                match owner {
                    OURS => t("Territory of the gang").to_string(),
                    LOCALS => t("For sale").into(),
                    o => tf!("Taken by force from {gang}", gang = faction_name(o, "")),
                }
            }).tinted(match owner {
                OURS => Some(g.rgb()),
                LOCALS => None,
                o => Some(FACTIONS[o as usize].color),
            })
        }).collect();
        let shown = list.get(self.cursor()).or(list.first()).copied();
        let (rows, blocks) = match shown {
            Some(i) => (rows, self.owner_blocks(g, i)),
            None => (vec![Row::new(t("Nothing here yet"), Act::Nothing)], Vec::new()),
        };
        View { title: t("TERRITORIES").into(), blocks, rows, tabs: PLACE_TABS.into(), photo: shown.map(|i| (i, self.angle)), ..Default::default() }
    }
    fn place(&self, g: &Gang, i: u8) -> View {
        let (p, owner) = (&PLACES[i as usize], g.owners[i as usize]);
        let mut rows = Vec::new();
        match owner {
            OURS => {
                rows.push(Row::new(t("Make it the headquarters"), Act::MakeHq(i)).note(t("Furniture and guards have to be placed again")).unless(g.hq.is_some_and(|h| h.place == i), t("It already is")));
                rows.extend(Self::lights_row(g, i));
                rows.push(Self::leave_row(g, i));
            }
            LOCALS => rows.push(self.for_sale(g, t("Buy"), p.price, Act::BuyPlace(i))),
            o => rows.push(Row::new(t("Attack"), Act::Attack(i)).value(plural("{n} person|{n} people", g.force(o, i)))
                .note(tf!("{gang} will not forget: -40 in the relation", gang = faction_name(o, "")))
                .unless(g.attack.is_some_and(|a| a.here), t("There is already an attack going on"))
                .unless(!self.here.is_some_and(|h| turf::of_place(i).holds(h.pos)), t("Go inside their territory first, with your people"))),
        }
        rows.push(Row::new(t("Show the way"), Act::Way(p.pos)).note(t("Marks the route on the map")));
        View { path: t("TERRITORIES").into(), title: p.title(), blocks: self.owner_blocks(g, i), rows, photo: Some((i, self.angle)), ..Default::default() }
    }
    /// The way back: the place is again what it was before the gang.
    fn leave_row(g: &Gang, i: u8) -> Row {
        let row = match g.hq.is_some_and(|h| h.place == i) {
            true => Row::new(t("Abandon the headquarters"), Act::Leave(i)).note(t("It goes back to how it was. Cash, stock and crew stay with you")),
            false => Row::new(t("Abandon this place"), Act::Leave(i)).note(t("It goes back to how it was, with its people. No money back")),
        };
        row.unless(g.attack.is_some_and(|a| a.here && a.place == i), t("There is already an attack going on"))
    }
    /// What is done right at a piece of furniture. Moving it is always the last thing.
    fn piece(&self, g: &Gang, thing: Thing) -> View {
        let s = &g.stock;
        let ours = |b: Block| toned(b, Tone::Ours);
        let nothing = |text: &str, note: &str| Row::new(text, Act::Nothing).note(note);
        let (blocks, mut rows) = match thing {
            Thing::Keys => {
                let rows = g.rides.iter().map(|r| {
                    let ride = &RIDES[r.ride as usize];
                    let row = |act: Act| Row::new(ride.name, act).art(ride.art);
                    match r.spot {
                        Some(p) => row(Act::Way([p.x, p.y, p.z])).value(self.here.map_or(String::new(), |h| meters(away([p.x, p.y, p.z], h.pos)))).note(t("Marks the route to it on the map")),
                        None => row(Act::Nothing).value(t("To be delivered")).note(t("Choose where it is delivered in Vehicles, on the phone")),
                    }
                }).collect::<Vec<_>>();
                let none = rows.is_empty().then(|| nothing(t("No vehicle yet"), t("The Shop, on the phone, sells cars, vans and motorcycles")));
                (vec![ours(measure(t("Vehicles"), format!("{} / {RIDES_MAX}", g.rides.len())))], rows.into_iter().chain(none).collect())
            }
            Thing::Safe => (self.money(g), self.cash_rows(g)),
            Thing::Guns => {
                let guns: u32 = s.guns.iter().map(|n| *n as u32).sum();
                let mut rows: Vec<Row> = (0..WEAPONS.len()).rev().filter(|w| s.guns[*w] > 0)
                    .map(|w| Row::new(tf!("Take {weapon}", weapon = t(WEAPONS[w].name)), Act::TakeGun(w as u8)).value(format!("× {}", s.guns[w])).note(t("Goes to your hand")).art(WEAPONS[w].art)).collect();
                if rows.is_empty() {
                    rows.push(nothing(t("No weapon here yet"), t("The Shop, on the phone, sells weapons and gear")));
                }
                let armed = g.crew.iter().filter(|m| m.weapon.is_some()).count();
                (vec![ours(measure(t("Weapons"), guns.to_string())), measure(t("Armed people"), format!("{armed} / {}", g.crew.len()))], rows)
            }
            Thing::Gear => {
                let (no_vest, no_medkit) = ((s.vests == 0, t("There is no vest in the stash")), (s.medkits == 0, t("There is no medkit in the stash")));
                let mut rows = vec![
                    Row::new(t("Use a medkit"), Act::Bandage).value(format!("× {}", s.medkits)).note(t("On you")).art(MEDKIT_ART).unless(no_medkit.0, no_medkit.1),
                ];
                rows.extend(g.crew.iter().enumerate().filter(|(_, m)| m.hurt > 0).map(|(i, m)| {
                    Row::new(tf!("Medkit for {name}", name = m.call()), Act::Heal(i as u8)).value(Self::doing(m)).art(MEDKIT_ART).unless(no_medkit.0, no_medkit.1)
                }));
                rows.extend(g.crew.iter().enumerate().filter(|(_, m)| !m.vest).map(|(i, m)| {
                    Row::new(tf!("Vest for {name}", name = m.call()), Act::Vest(i as u8)).art(VEST_ART).unless(no_vest.0, no_vest.1)
                }));
                let with = g.crew.iter().filter(|m| m.vest).count();
                let hurt = g.crew.iter().filter(|m| m.hurt > 0).count();
                (vec![ours(measure(t("Vests and medkits"), format!("{} · {}", s.vests, s.medkits))), measure(t("People with a vest"), format!("{with} / {}", g.crew.len())), measure(t("Hurt people"), hurt.to_string())], rows)
            }
            Thing::Shelf(_) => {
                let [_, product] = Self::room_blocks(g);
                let mut blocks = vec![ours(product)];
                blocks.extend((0..3).filter(|i| s.goods[*i] > 0 || *i == g.makes as usize).map(|i| measure(t(GOODS[i].name), s.goods[i].to_string())));
                blocks.push(Self::pace_of(g, Job::Sell));
                (blocks, vec![Self::sell_all_row(g), self.shelf_row(g)])
            }
            Thing::Drums => {
                let [material, _] = Self::room_blocks(g);
                (vec![ours(material), Self::pace_of(g, Job::Gather)], vec![self.material_row(g)])
            }
            Thing::Bench(_) => {
                let [material, product] = Self::room_blocks(g);
                (vec![ours(Self::pace_of(g, Job::Make)), material, product], vec![Self::product_row(g), self.bench_row(g)])
            }
        };
        rows.push(Row::new(t("Move it"), Act::Put(thing)).note(t("Chooses another place for it")));
        View { path: g.call().to_uppercase(), title: g.name_of(thing).to_uppercase(), blocks, rows, ..Default::default() }
    }

    // Buttons ----------------------------------------------------------------------------------------------------------

    fn move_cursor(&mut self, count: usize, step: isize) {
        if let Some((_, c)) = self.stack.last_mut() {
            *c = (*c as isize + step).rem_euclid(count.max(1) as isize) as usize;
        }
    }
    fn move_on_keyboard(&mut self, b: Button) {
        let Some((_, c)) = self.stack.last_mut() else { return };
        let i = *c;
        *c = match (b, i) {
            (Button::Up, 0..=9) => KEY_SAVE,
            (Button::Up, KEY_SPACE) => 43,
            (Button::Up, KEY_ERASE) => 48,
            (Button::Up, KEY_SAVE) => KEY_SPACE,
            (Button::Up, _) => i - 10,
            (Button::Down, 40..=46) => KEY_SPACE,
            (Button::Down, 47..=49) => KEY_ERASE,
            (Button::Down, KEY_SPACE | KEY_ERASE) => KEY_SAVE,
            (Button::Down, KEY_SAVE) => 0,
            (Button::Down, _) => i + 10,
            (Button::Left | Button::Right, KEY_SAVE) => KEY_SAVE,
            (Button::Left | Button::Right, KEY_SPACE) => KEY_ERASE,
            (Button::Left | Button::Right, KEY_ERASE) => KEY_SPACE,
            (Button::Left, _) => if i % 10 == 0 { i + 9 } else { i - 1 },
            (Button::Right, _) => if i % 10 == 9 { i - 9 } else { i + 1 },
            _ => i,
        };
    }
    /// A letter from the real keyboard, or empty to erase.
    pub fn type_text(&mut self, c: Option<char>) {
        match c {
            None => drop(self.draft.pop()),
            Some(c) if name_letter(c) && self.draft.chars().count() < NAME_MAX => {
                let starts = self.draft.chars().last().is_none_or(|l| l == ' ');
                if c != ' ' || !starts {
                    self.draft.push(if starts { capital(c) } else { c });
                }
            }
            _ => {}
        }
    }

    /// Enter right after typing on the real keyboard is for Save, wherever the highlight was.
    pub fn done_typing(&mut self, g: &Gang) {
        let last = self.view(g).rows.len().saturating_sub(1);
        if let (Some(Screen::Name), Some((_, c))) = (self.screen(), self.stack.last_mut()) {
            *c = last;
        }
    }

    pub fn press(&mut self, b: Button, g: &mut Gang, wallet: &mut dyn Wallet) -> Option<Request> {
        let screen = self.screen()?;
        if screen == Screen::Name && !matches!(b, Button::Accept | Button::Back) {
            self.move_on_keyboard(b);
            return None;
        }
        if let Screen::Keypad(door) = screen {
            return self.press_keypad(b, door, g);
        }
        if b == Button::Back {
            self.stack.pop();
            (self.message, self.sure) = (None, None);
            return self.stack.is_empty().then_some(Request::Close);
        }
        let view = self.view(g);
        let cursor = self.cursor().min(view.rows.len().saturating_sub(1));
        match b {
            Button::Up | Button::Down => {
                self.sure = None;
                self.move_cursor(view.rows.len(), if b == Button::Up { -1 } else { 1 });
                if screen == Screen::Places {
                    self.angle = 0;
                }
                return None;
            }
            Button::TabLeft | Button::TabRight if !view.tabs.is_empty() => {
                let n = view.tabs.len();
                self.tab = (self.tab + if b == Button::TabLeft { n - 1 } else { 1 }) % n;
                self.angle = 0;
                if let Some((_, c)) = self.stack.last_mut() {
                    *c = 0;
                }
                return None;
            }
            Button::Alt | Button::Extra if view.photo.is_some() => {
                self.angle = (self.angle + if b == Button::Alt { 2 } else { 1 }) % 3;
                return None;
            }
            Button::TabLeft | Button::TabRight | Button::Alt | Button::Extra => return None,
            _ => {}
        }
        let row = view.rows.get(cursor)?;
        if matches!(b, Button::Left | Button::Right) && !row.adjusts {
            return None;
        }
        if let Some(why) = &row.why {
            self.say(why.clone(), false);
            return None;
        }
        self.act(row.act, if b == Button::Left { -1 } else { 1 }, g, wallet)
    }

    /// The keypad itself: Back erases, and with nothing written it leaves.
    fn press_keypad(&mut self, b: Button, door: u8, g: &mut Gang) -> Option<Request> {
        match b {
            Button::Back if self.keypad.digits.pop().is_some() => self.message = None,
            Button::Back => {
                self.close();
                return Some(Request::Close);
            }
            Button::Accept => match self.keypad.key {
                ERASE => {
                    self.keypad.digits.clear();
                    self.message = None;
                }
                ENTER => return self.enter_code(door, g),
                digit => return self.write_digit(digit, door, g),
            },
            _ => self.keypad.walk(b),
        }
        None
    }
    /// A digit, from the keypad or from the real keyboard. The last one of a code that already exists tries it at once; a new
    /// one waits for the green key.
    pub fn write_digit(&mut self, digit: u8, door: u8, g: &mut Gang) -> Option<Request> {
        self.message = None;
        if !self.keypad.write(digit) {
            return None;
        }
        self.keypad.key = ENTER;
        if g.code.is_some() { self.enter_code(door, g) } else { None }
    }
    fn enter_code(&mut self, door: u8, g: &mut Gang) -> Option<Request> {
        match self.keypad.enter(g) {
            Tried::Short => self.say(t("The code has four digits"), false),
            Tried::Wrong => {
                self.wrong += 1;
                if self.wrong >= WRONG_MAX {
                    self.wrong = 0;
                    self.close();
                    return Some(Request::Shock(door));
                }
                self.say(if self.wrong + 1 == WRONG_MAX { t("Wrong code. One more and it shocks you") } else { t("Wrong code") }, false);
            }
            Tried::Chosen | Tried::Right => {
                self.wrong = 0;
                let then = self.keypad.then;
                self.close();
                return Some(Request::Typed(door, then));
            }
        }
        None
    }

    /// The gang pays with its cash, and the player pays what is missing.
    fn pay(&mut self, g: &mut Gang, wallet: &mut dyn Wallet, price: i64) -> bool {
        let part = g.cash.clamp(0, price);
        if price > part {
            if let Err(r) = wallet.charge(price - part) {
                self.say(t(if r == Refusal::NoMoney { NO_MONEY } else { BUSY }), false);
                return false;
            }
        }
        g.cash -= part;
        true
    }
    /// What cannot be undone asks for a second press.
    fn is_sure(&mut self, act: Act) -> bool {
        if self.sure.take() == Some(act) {
            self.message = None;
            return true;
        }
        self.say(t(PRESS_AGAIN), false);
        self.sure = Some(act);
        false
    }
    /// The crew does what was asked and answers in the group.
    pub fn follow_order(&mut self, o: Order, g: &mut Gang) {
        g.order(o);
        let who = g.crew.first().map_or(g.call(), |m| m.call()).to_string();
        self.hear(Line { who, text: o.answer(g) });
    }
    /// Someone on the street joins, paid like everything else. False when there is no room or no money: `message` says it.
    pub fn hire(&mut self, c: Candidate, g: &mut Gang, wallet: &mut dyn Wallet) -> bool {
        if g.crew.len() >= g.crew_max() {
            self.say(t("The gang is full. Each territory makes room for 2 more"), false);
            return false;
        }
        if !self.pay(g, wallet, c.price) {
            return false;
        }
        let name = c.member.call();
        g.hire(c);
        self.told(g, News::Joined(name));
        true
    }
    /// A new piece for the headquarters: with the player there, it goes straight to their hand.
    fn bought(&mut self, g: &Gang, thing: Thing) -> Option<Request> {
        if self.at_hq(g) {
            return Some(Request::Place(thing, false));
        }
        self.say(t("Bought. Place it at the headquarters"), true);
        None
    }
    fn told(&mut self, g: &Gang, news: News) {
        self.hear(news.line(g));
    }

    fn act(&mut self, act: Act, side: i64, g: &mut Gang, wallet: &mut dyn Wallet) -> Option<Request> {
        let turn = |now: usize, count: usize| (now as i64 + side).rem_euclid(count as i64) as usize;
        match act {
            Act::Nothing => {}
            Act::Go(s) => {
                self.go(s);
                // On the first thing that can be done there.
                let first = self.rows(g).iter().position(Row::can);
                if let (Some(first), Some((_, c))) = (first.filter(|_| s != Screen::Name), self.stack.last_mut()) {
                    *c = first;
                }
            }
            Act::Full(s) => {
                self.first_tab = match self.screen() {
                    Some(Screen::Rival(_)) => 2,
                    _ if g.hq.is_none() => 1,
                    _ => 0,
                };
                return Some(Request::Full(s));
            }
            Act::Key(c) => self.type_text(Some(c)),
            Act::Space => self.type_text(Some(' ')),
            Act::Erase => self.type_text(None),
            Act::SaveName => {
                g.name = clean_name(&self.draft);
                self.stack.pop();
                self.say(t("Name saved"), true);
                return g.founded.then_some(Request::Renamed);
            }
            Act::Found => {
                g.founded = true;
                self.stack = vec![(Screen::Home, 8)];
                self.say(t("The gang exists. Now choose the headquarters"), true);
                return Some(Request::Founded);
            }
            Act::Color => g.color = turn(g.color as usize, COLORS.len()) as u8,
            Act::Makes => {
                let mut next = turn(g.makes as usize, 3);
                while !g.can_make(next) {
                    next = turn(next, 3);
                }
                if next == g.makes as usize {
                    self.say(tf!("{product} needs {n} territories", product = t(GOODS[1].name), n = GOODS[1].turf), false);
                }
                g.makes = next as u8;
            }
            Act::Job(i) => {
                let m = g.crew.get_mut(i as usize)?;
                let now = Job::ALL.iter().position(|j| *j == m.job).unwrap_or(0);
                m.job = Job::ALL[turn(now, Job::ALL.len())];
                // Who has a job to do no longer walks with the player.
                let (job, name, left) = (m.job, m.call(), std::mem::take(&mut m.follows));
                self.message = None;
                if let Some(why) = g.lacks_for(job) {
                    self.say(why, false);
                } else if left && g.hq.is_some() {
                    self.say(tf!("{name} goes to the headquarters", name = name), true);
                }
            }
            Act::Arm(i, w) => {
                if g.arm(i as usize, w) {
                    self.stack.pop();
                    self.say(t("Done"), true);
                }
            }
            Act::Vest(i) => {
                let m = g.crew.get_mut(i as usize)?;
                if m.vest {
                    g.stock.vests = g.stock.vests.saturating_add(1);
                } else {
                    g.stock.vests = g.stock.vests.checked_sub(1)?;
                }
                m.vest = !m.vest;
            }
            Act::Follow(i) => {
                let yes = !g.crew.get(i as usize)?.follows;
                g.follow(i as usize, yes);
            }
            Act::Heal(i) => {
                g.stock.medkits = g.stock.medkits.checked_sub(1)?;
                g.crew.get_mut(i as usize)?.hurt = 0;
                self.say(t("Good as new"), true);
            }
            Act::Fire(i) => {
                if self.is_sure(act) {
                    g.fire(i as usize);
                    self.check(g);
                    if self.stack.is_empty() {
                        return Some(Request::Close);
                    }
                }
            }
            Act::Order(o) => {
                self.hear(Line { who: String::new(), text: o.text().into() });
                self.follow_order(o, g);
                return Some(Request::Ordered(o));
            }
            Act::Scout => return Some(Request::Scout),
            Act::Gift(f) => {
                if self.pay(g, wallet, GIFT) {
                    g.gift(f);
                    self.say(tf!("{gang} liked it", gang = FACTIONS[f as usize].title()), true);
                }
            }
            Act::Deal(f) => {
                if self.pay(g, wallet, DEAL) {
                    g.deal(f);
                    self.say(tf!("You and {gang} are partners now", gang = FACTIONS[f as usize].title()), true);
                }
            }
            Act::BreakDeal(f) => {
                if self.is_sure(act) {
                    g.partners[f as usize] = false;
                    g.relations[f as usize] = (g.relations[f as usize] - 30).max(-100);
                }
            }
            Act::BuyMaterial => {
                let lot = MATERIAL_LOT.min(g.room().saturating_sub(g.stock.material));
                if self.pay(g, wallet, lot as i64 * MATERIAL_PRICE) {
                    g.stock.material += lot;
                    self.say(t("Bought"), true);
                }
            }
            Act::BuyGun(w) => {
                if g.stock.guns[w as usize] < u8::MAX && self.pay(g, wallet, WEAPONS[w as usize].price) {
                    g.stock.guns[w as usize] += 1;
                    self.say(t("Bought"), true);
                }
            }
            Act::BuyVest => {
                if g.stock.vests < u8::MAX && self.pay(g, wallet, VEST_PRICE) {
                    g.stock.vests += 1;
                    self.say(t("Bought"), true);
                }
            }
            Act::BuyMedkit => {
                if g.stock.medkits < u8::MAX && self.pay(g, wallet, MEDKIT_PRICE) {
                    g.stock.medkits += 1;
                    self.say(t("Bought"), true);
                }
            }
            Act::BuyRide(r) => {
                if self.pay(g, wallet, RIDES[r as usize].price) {
                    g.rides.push(Owned { ride: r, spot: None });
                    self.stack = vec![(Screen::Home, 7), (Screen::Garage, g.rides.len() - 1), (Screen::Vehicle(g.rides.len() as u8 - 1), 0)];
                    self.say(t("Bought. Choose where it is delivered"), true);
                    self.told(g, News::Bought(RIDES[r as usize].name));
                }
            }
            Act::BuyShelf => {
                let price = *SHELF_PRICES.get(g.shelves as usize - 1)?;
                if self.pay(g, wallet, price) {
                    g.shelves += 1;
                    return self.bought(g, Thing::Shelf(g.shelves - 1));
                }
            }
            Act::BuyBench => {
                if self.pay(g, wallet, BENCH_PRICE) {
                    g.benches += 1;
                    return self.bought(g, Thing::Bench(g.benches - 1));
                }
            }
            Act::SellAll => {
                let value = g.worth() * 8 / 10;
                g.cash += value;
                g.today.income += value;
                g.today.sold += g.goods();
                g.stock.goods = [0; 3];
                self.say(tf!("Sold for {value}", value = dollars(value)), true);
            }
            Act::Park(i) => {
                let h = self.here?;
                let o = g.rides.get_mut(i as usize)?;
                let (s, c) = h.heading.sin_cos();
                // Delivered in front of the player; parked, right where it is.
                let ahead = if o.spot.is_none() { DELIVERED } else { 0.0 };
                o.spot = Some(Spot { x: h.pos[0] - s * ahead, y: h.pos[1] + c * ahead, z: h.pos[2], heading: h.heading });
                self.say(t("Done"), true);
            }
            Act::Way(p) => {
                self.say(t("Marked on the map"), true);
                return Some(Request::Way(p));
            }
            Act::SellRide(i) => {
                if self.is_sure(act) {
                    let o = g.rides.remove(i as usize);
                    g.cash += sale_price(o.ride);
                    self.check(g);
                    self.say(t("Sold"), true);
                    return Some(Request::Drives(o));
                }
            }
            Act::Disband => {
                if self.is_sure(act) {
                    *g = Gang::new(g.dice(u64::MAX));
                    return Some(Request::Disbanded);
                }
            }
            Act::GateHere => {
                let h = self.here?;
                g.gate = Some(Spot { x: h.pos[0], y: h.pos[1], z: h.pos[2], heading: h.heading });
                self.say(t("Done"), true);
            }
            Act::Put(thing) => return Some(Request::Place(thing, false)),
            Act::PutAll => return g.unplaced().next().map(|t| Request::Place(t, true)),
            Act::PutCash(v) => match wallet.charge(v) {
                Ok(()) => {
                    g.cash += v;
                    self.say(t("Done"), true);
                }
                Err(r) => self.say(t(if r == Refusal::NoMoney { NO_MONEY } else { BUSY }), false),
            },
            Act::TakeCash(v) => match wallet.receive(v) {
                Ok(()) => {
                    g.cash -= v;
                    self.say(t("Done"), true);
                }
                Err(_) => self.say(t(BUSY), false),
            },
            Act::BuyPlace(i) => {
                if self.pay(g, wallet, PLACES[i as usize].price) {
                    g.owners[i as usize] = OURS;
                    if g.hq.is_none() {
                        g.settle(Hq { place: i, pos: PLACES[i as usize].pos });
                        self.say(t("Bought. It is the headquarters now"), true);
                    } else {
                        self.say(t("Bought"), true);
                    }
                }
            }
            Act::MakeHq(i) => {
                if g.hq.is_none() || self.is_sure(act) {
                    g.settle(Hq { place: i, pos: PLACES[i as usize].pos });
                    self.say(t("This is the headquarters now"), true);
                }
            }
            Act::Leave(i) => {
                if self.is_sure(act) {
                    g.abandon(i);
                    self.say(t("It is not of the gang anymore"), true);
                    return Some(Request::Left(i));
                }
            }
            Act::Attack(i) => return Some(Request::Attack(i)),
            Act::TakeGun(w) => {
                let n = &mut g.stock.guns[w as usize];
                *n = n.checked_sub(1)?;
                self.check(g);
                return Some(Request::GiveGun(w));
            }
            Act::Bandage => {
                g.stock.medkits = g.stock.medkits.checked_sub(1)?;
                return Some(Request::Bandage);
            }
            Act::Fit => return Some(Request::Fit),
            Act::OpenDoor(i) => return Some(Request::Open(i)),
            Act::Door(i) => {
                let d = g.doors.get_mut(i as usize)?;
                d.open = !d.open;
            }
            Act::Lights(i) => g.switch_lights(i),
            Act::Turn(i) => {
                let d = g.doors.get_mut(i as usize)?;
                d.faces_out = !d.faces_out;
                if let Some(o) = self.here.as_mut().and_then(|h| h.outside.as_mut()) {
                    *o = !*o;
                }
            }
            Act::RemoveDoor(i) => {
                if self.is_sure(act) && g.take_off(i as usize) {
                    // The others change places in the list.
                    self.stack.pop();
                    self.check(g);
                    self.say(t("Done"), true);
                }
            }
            Act::ForgetCode => {
                if self.is_sure(act) {
                    g.code = None;
                    self.say(t("The next keypad you use asks for the new code"), true);
                }
            }
        }
        None
    }
}

pub fn weapon_name(w: Option<u8>) -> &'static str {
    w.map_or_else(|| t("No weapon"), |w| t(WEAPONS[w as usize].name))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::lang::{speak, Lang};

    pub struct Money(pub i64);
    impl Wallet for Money {
        fn balance(&mut self) -> Option<i64> {
            Some(self.0)
        }
        fn charge(&mut self, value: i64) -> Result<(), Refusal> {
            if self.0 < value {
                return Err(Refusal::NoMoney);
            }
            self.0 -= value;
            Ok(())
        }
        fn receive(&mut self, value: i64) -> Result<(), Refusal> {
            self.0 += value;
            Ok(())
        }
    }

    /// A gang with everything the screens can show.
    pub fn full() -> Gang {
        let mut g = Gang::new(3);
        (g.founded, g.name, g.color, g.cash) = (true, "Os Caras do Sul".into(), 0, 48_250);
        g.owners[..6].fill(OURS);
        g.owners[27] = OURS;
        g.settle(Hq { place: 6, pos: PLACES[6].pos });
        g.relations = [-80, 12, -35, 55, 0, -5, 41, -100];
        g.partners[3] = true;
        for i in 0..12 {
            let c = g.candidate(&[]);
            let m = Member {
                job: Job::ALL[i % 5], weapon: (i % 3 > 0).then_some(i as u8), vest: i % 4 == 0, xp: 60 * i as u16, loyalty: 8 * i as u8 + 5, hurt: if i == 5 { 400 } else { 0 },
                follows: i == 7, ..c.member
            };
            g.crew.push(m);
        }
        g.stock = Stock { material: 87, goods: [44, 12, 9], guns: [1, 0, 2, 0, 3, 1, 0, 0, 1, 0, 0, 2], vests: 2, medkits: 1 };
        (g.shelves, g.benches, g.makes) = (2, 1, 2);
        g.rides = vec![Owned { ride: 7, spot: Some(Spot { x: -6540.0, y: 4300.0, z: 3.0, heading: 0.0 }) }, Owned { ride: 13, spot: None }];
        for t in [Thing::Keys, Thing::Safe, Thing::Shelf(0), Thing::Shelf(1), Thing::Drums] {
            g.put(t, Some(Spot::default()));
        }
        let hq = PLACES[6].pos;
        g.doors = [false, true].map(|open| Door { id: 0xD0 + open as u64, pos: [hq[0] + 3.0 + open as u8 as f32 * 6.0, hq[1], hq[2]], heading: 1.5, width: 1.1, open, faces_out: true, was_free: open, by: 0 }).into();
        g.code = Some(74);
        g.attack = Some(Attack { by: 0, place: 27, left: 96, here: false });
        g
    }
    pub fn opened(screen: Screen) -> Menu {
        let mut m = Menu::default();
        m.open(screen);
        m.balances = Balances { wallet: Some(12_345), buckme: Some(300_000) };
        m.here = Some(Here { pos: [-6540.0, 4310.0, 5.0], ..Default::default() });
        m
    }
    pub fn every_screen() -> Vec<Screen> {
        use Screen::*;
        let mut all = vec![Start, Name, Home, Group, Crew, Member(0), Member(5), Member(7), Gun(1), Business, Cash, Stash, Gangs, Rival(0), Rival(3), Rival(6), Shop, ShopGuns, ShopRides, ShopBase,
            Garage, Vehicle(0), Vehicle(1), Base, Furniture, Doors, Door(1), Places, Place(0), Place(12), Place(30), Talk(2)];
        all.extend(every_piece().map(Piece));
        all
    }
    pub fn every_piece() -> [Thing; 7] {
        [Thing::Keys, Thing::Safe, Thing::Guns, Thing::Gear, Thing::Shelf(0), Thing::Drums, Thing::Bench(0)]
    }

    /// Every row of every page is pressed: each one changes something, opens something, asks for something or says why
    /// not; and Back always leads out.
    #[test]
    fn no_row_is_dead_and_no_page_is_a_trap() {
        let mut empty = Gang::new(9);
        empty.name = "X".into();
        for g in [full(), empty] {
            for screen in every_screen() {
                let start = opened(screen);
                let rows = start.rows(&g);
                for (i, row) in rows.iter().enumerate() {
                    let (mut m, mut g2, mut money) = (start.clone(), g.clone(), Money(1_000_000));
                    m.stack[0].1 = i;
                    let before = (m.stack.clone(), m.draft.clone());
                    let r = m.press(Button::Accept, &mut g2, &mut money);
                    let changed = r.is_some() || g2 != g || (m.stack.clone(), m.draft.clone()) != before || m.message.is_some();
                    assert!(changed || matches!(row.act, Act::Nothing | Act::Space | Act::Erase), "{screen:?}, row {i}: {row:?}");
                    assert!(g2.cash >= 0 && g2.stock.goods.iter().all(|n| *n < 1_000));
                    for _ in 0..9 {
                        if m.screen().is_none() {
                            break;
                        }
                        m.press(Button::Back, &mut g2, &mut money);
                    }
                    assert_eq!(m.screen(), None, "{screen:?}, row {i}");
                }
            }
        }
    }

    #[test]
    fn pages_that_exist_have_a_title_and_a_row() {
        let g = full();
        for screen in every_screen() {
            let v = opened(screen).view(&g);
            assert!(!v.title.is_empty() && !v.rows.is_empty(), "{screen:?}");
            assert_eq!(v.photo.is_some(), matches!(screen, Screen::Places | Screen::Place(_)));
        }
    }

    #[test]
    fn the_gang_pays_first_and_the_player_pays_the_rest() {
        let (mut g, mut m, mut money) = (full(), opened(Screen::ShopBase), Money(5_000));
        g.cash = 12_000;
        assert_eq!(m.rows(&g)[0].note, "60 more of material and of product");
        m.press(Button::Accept, &mut g, &mut money);
        // The third shelf costs 15,000.
        assert_eq!((g.cash, money.0, g.shelves), (0, 2_000, 3));
        m.press(Button::Accept, &mut g, &mut money);
        assert_eq!((g.cash, money.0, g.shelves), (0, 2_000, 3), "nothing is charged when it does not add up");
        assert_eq!(m.message.as_ref().unwrap().text, NO_MONEY);
    }

    /// Each thing in its own place: the money only at the safe, the guns only at the gun locker and so on.
    #[test]
    fn each_piece_of_furniture_only_has_what_is_kept_in_it() {
        let mut g = full();
        let acts = |g: &Gang, t: Thing| opened(Screen::Piece(t)).rows(g).into_iter().map(|r| r.act).collect::<Vec<_>>();
        let of = |g: &Gang, t: Thing, is: fn(&Act) -> bool| {
            let v = acts(g, t);
            assert_eq!(v.last(), Some(&Act::Put(t)), "it can be moved");
            v[..v.len() - 1].iter().all(is)
        };
        assert!(of(&g, Thing::Keys, |a| matches!(a, Act::Way(_) | Act::Nothing)) && acts(&g, Thing::Keys).len() == 3);
        assert!(of(&g, Thing::Safe, |a| matches!(a, Act::PutCash(_) | Act::TakeCash(_))));
        assert!(of(&g, Thing::Guns, |a| matches!(a, Act::TakeGun(_))) && acts(&g, Thing::Guns).len() == 7);
        assert!(of(&g, Thing::Gear, |a| matches!(a, Act::Bandage | Act::Heal(5) | Act::Vest(_))));
        assert!(of(&g, Thing::Shelf(1), |a| matches!(a, Act::SellAll | Act::BuyShelf)));
        assert!(of(&g, Thing::Drums, |a| *a == Act::BuyMaterial));
        assert!(of(&g, Thing::Bench(0), |a| matches!(a, Act::Makes | Act::BuyBench)));
        // With nothing in them, they still say what they are for.
        (g.stock, g.rides) = (Stock::default(), Vec::new());
        for t in [Thing::Keys, Thing::Guns] {
            let rows = opened(Screen::Piece(t)).rows(&g);
            assert!(rows.len() == 2 && rows[0].act == Act::Nothing && !rows[0].note.is_empty(), "{t:?}: {rows:?}");
        }
        let mut m = opened(Screen::Piece(Thing::Gear));
        assert_eq!((m.press(Button::Accept, &mut g, &mut Money(0)), g.stock.vests), (None, 0));
        assert!(m.message.is_some());
        (g.stock.vests, g.stock.medkits) = (1, 1);
        assert_eq!((m.press(Button::Accept, &mut g, &mut Money(0)), g.stock.medkits), (Some(Request::Bandage), 0));
    }

    #[test]
    fn the_furniture_is_placed_all_at_once_or_one_by_one() {
        let (mut g, mut money) = (full(), Money(90_000));
        let mut m = opened(Screen::Furniture);
        m.here = Some(Here { pos: g.hq.unwrap().pos, ..Default::default() });
        // What is missing, in the order of the wall.
        assert_eq!(m.press(Button::Accept, &mut g, &mut money), Some(Request::Place(Thing::Guns, true)));
        let rows = m.rows(&g);
        assert_eq!((rows.len(), rows[0].value.as_str()), (1 + 8 + 1, "3 pieces"));
        assert_eq!(rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>()[5..8], ["Product shelf 1", "Product shelf 2", "Material drums"]);
        m.stack[0].1 = 2;
        assert_eq!(m.press(Button::Accept, &mut g, &mut money), Some(Request::Place(Thing::Safe, false)));
        for t in Thing::ALL {
            g.put(t, Some(Spot::default()));
        }
        assert!(!m.rows(&g)[0].can(), "everything is in its place");
        // A new one goes to the hand of who is there; from far away it waits.
        for (pos, asks) in [(g.hq.unwrap().pos, Some(Request::Place(Thing::Shelf(2), false))), ([0.0; 3], None)] {
            let (mut g, mut m) = (g.clone(), opened(Screen::ShopBase));
            m.here = Some(Here { pos, ..Default::default() });
            assert_eq!((m.press(Button::Accept, &mut g, &mut money), g.shelves), (asks.clone(), 3));
            assert_eq!(m.message.is_some(), asks.is_none());
        }
        m.here = Some(Here::default());
        assert!(m.rows(&g).iter().take(9).all(|r| !r.can()), "only from inside the headquarters");
    }

    #[test]
    fn firing_and_selling_ask_twice() {
        let (mut g, mut m, mut money) = (full(), opened(Screen::Vehicle(0)), Money(0));
        m.stack[0].1 = 2;
        assert_eq!(m.press(Button::Accept, &mut g, &mut money), None);
        assert_eq!((g.rides.len(), m.message.as_ref().unwrap().text.as_str()), (2, PRESS_AGAIN));
        // Moving away forgets the first press.
        m.press(Button::Down, &mut g, &mut money);
        m.press(Button::Up, &mut g, &mut money);
        assert_eq!(m.press(Button::Accept, &mut g, &mut money), None);
        let r = m.press(Button::Accept, &mut g, &mut money);
        assert!(matches!(r, Some(Request::Drives(Owned { ride: 7, .. }))));
        assert_eq!((g.rides.len(), g.cash), (1, 48_250 + 8_400));
    }

    #[test]
    fn a_new_gang_goes_from_the_name_to_the_headquarters() {
        let (mut g, mut m, mut money) = (Gang::new(4), opened(Screen::Start), Money(70_000));
        assert!(!m.rows(&g)[2].can());
        m.press(Button::Accept, &mut g, &mut money);
        assert_eq!(m.screen(), Some(Screen::Name));
        // Down one line: "q" as a capital, then "w".
        for b in [Button::Down, Button::Accept, Button::Right, Button::Accept] {
            m.press(b, &mut g, &mut money);
        }
        assert_eq!(m.draft, "Qw");
        m.type_text(Some('é'));
        m.type_text(Some('|'));
        m.stack[1].1 = KEY_SAVE;
        m.press(Button::Accept, &mut g, &mut money);
        assert_eq!((g.name.as_str(), m.screen()), ("Qwé", Some(Screen::Start)));
        m.stack[0].1 = 2;
        assert_eq!(m.press(Button::Accept, &mut g, &mut money), Some(Request::Founded));
        assert!(g.founded && m.screen() == Some(Screen::Home));
        m.open(Screen::Place(36));
        m.press(Button::Accept, &mut g, &mut money);
        assert_eq!((g.hq.map(|h| h.place), g.owners[36], money.0), (Some(36), OURS, 10_000));
    }

    /// The way back of who regrets it: the place is what it was before, and what the gang keeps stays with it.
    #[test]
    fn a_place_can_be_abandoned_even_the_headquarters() {
        let (mut g, mut money) = (full(), Money(500));
        (g.owners[36], g.attack) = (OURS, Some(Attack { by: 0, place: 36, left: 30, here: true }));
        let press = |m: &mut Menu, g: &mut Gang, money: &mut Money| {
            m.stack.last_mut().unwrap().1 = m.rows(g).iter().position(|r| matches!(r.act, Act::Leave(_))).expect("there is a way out");
            m.press(Button::Accept, g, money)
        };
        // Not in the middle of a fight for it, and never with a single press.
        let mut m = opened(Screen::Place(36));
        assert_eq!((press(&mut m, &mut g, &mut money), g.owners[36]), (None, OURS));
        g.attack = Some(Attack { by: 0, place: 36, left: 30, here: false });
        let before = g.clone();
        assert_eq!((press(&mut m, &mut g, &mut money), &g), (None, &before));
        assert_eq!(press(&mut m, &mut g, &mut money), Some(Request::Left(36)));
        assert_eq!((g.owners[36], g.attack, g.hq, money.0), (PLACES[36].owner, None, before.hq, 500));
        assert!(!m.rows(&g).iter().any(|r| matches!(r.act, Act::Leave(_))), "it is of someone else now");
        // The headquarters, in its own page.
        let mut m = opened(Screen::Base);
        assert_eq!(press(&mut m, &mut g, &mut money), None);
        assert_eq!(press(&mut m, &mut g, &mut money), Some(Request::Left(6)));
        assert_eq!((g.hq, g.owners[6], g.placed().count(), g.gate, g.doors.len()), (None, PLACES[6].owner, 0, None, 0));
        assert_eq!((g.cash, &g.stock, g.crew.len(), g.rides.len(), g.shelves), (before.cash, &before.stock, before.crew.len(), before.rides.len(), before.shelves));
        assert!(g.can_make(g.makes as usize) && !m.rows(&g).iter().any(|r| matches!(r.act, Act::Leave(_))));
        // Another place of the gang can be the next one at once.
        let mut m = opened(Screen::Place(27));
        m.press(Button::Accept, &mut g, &mut money);
        assert_eq!(g.hq.map(|h| h.place), Some(27));
    }

    #[test]
    fn an_attack_needs_the_player_there() {
        let (mut g, mut money) = (full(), Money(0));
        let mut m = opened(Screen::Place(12));
        assert_eq!(m.press(Button::Accept, &mut g, &mut money), None);
        assert!(!m.message.as_ref().unwrap().good);
        m.here = Some(Here { pos: PLACES[12].pos, ..Default::default() });
        assert_eq!(m.press(Button::Accept, &mut g, &mut money), Some(Request::Attack(12)));
    }

    #[test]
    fn the_places_open_on_what_the_player_went_for() {
        for (from, has_hq, tab) in [(Screen::Base, false, 1), (Screen::Home, true, 0), (Screen::Rival(2), true, 2)] {
            let (mut g, mut money) = (full(), Money(0));
            if !has_hq {
                g.hq = None;
            }
            let mut m = opened(from);
            m.stack[0].1 = m.rows(&g).iter().position(|r| r.act == Act::Full(Screen::Places)).unwrap();
            assert_eq!(m.press(Button::Accept, &mut g, &mut money), Some(Request::Full(Screen::Places)));
            m.open(Screen::Places);
            assert_eq!(m.tab(), tab, "{from:?}");
            m.open(Screen::Places);
            assert_eq!(m.tab(), 0);
        }
    }

    #[test]
    fn tabs_and_photos_of_the_places() {
        let (mut g, mut m, mut money) = (full(), opened(Screen::Places), Money(0));
        // The closest one first: the player is at the Brooks Boatworks.
        assert_eq!((m.rows(&g).len(), m.view(&g).photo), (40, Some((6, 0))));
        m.press(Button::Extra, &mut g, &mut money);
        assert_eq!(m.view(&g).photo, Some((6, 1)));
        m.press(Button::Down, &mut g, &mut money);
        assert_eq!(m.view(&g).photo.unwrap().1, 0);
        let mut counts = Vec::new();
        for _ in 0..4 {
            counts.push(m.rows(&g).len());
            m.press(Button::TabRight, &mut g, &mut money);
        }
        assert_eq!(counts, [40, 12, 20, 8]);
        let mut poor = Gang::new(1);
        m.tab = 3;
        assert_eq!(m.rows(&poor)[0].act, Act::Nothing);
        assert_eq!(m.press(Button::Accept, &mut poor, &mut money), None);
    }

    #[test]
    fn what_cannot_be_bought_has_a_reason_and_no_price() {
        let mut g = full();
        g.shelves = 4;
        g.stock.material = g.room() + 5;
        g.stock.goods = [0; 3];
        for (screen, act, words) in [(Screen::ShopBase, Act::BuyShelf, "Another shelf"), (Screen::Business, Act::BuyMaterial, "Buy 20 of material"), (Screen::Business, Act::SellAll, "Sell it all to a partner")] {
            let row = opened(screen).rows(&g).into_iter().find(|r| r.act == act).unwrap();
            assert_eq!((row.text.as_str(), row.value.as_str(), row.why.is_some()), (words, "", true));
        }
    }

    /// Only who put the keypad takes it off, and only who put the first one changes the code. Nobody is kept from it when it
    /// is not known.
    #[test]
    fn the_keypad_is_of_who_put_it_there() {
        const JASON: u32 = 11;
        const LUCIA: u32 = 22;
        let mut g = full();
        (g.doors[0].by, g.doors[1].by) = (JASON, LUCIA);
        let row = |g: &Gang, who: u32, screen: Screen, act: Act| {
            let mut m = opened(screen);
            m.here.as_mut().unwrap().who = who;
            m.rows(g).into_iter().find(|r| r.act == act).unwrap().can()
        };
        for (who, mine) in [(JASON, [true, false]), (LUCIA, [false, true]), (0, [true, true])] {
            assert_eq!([0, 1].map(|i| row(&g, who, Screen::Door(i), Act::RemoveDoor(i))), mine, "{who}");
            assert_eq!(row(&g, who, Screen::Doors, Act::ForgetCode), mine[0], "{who}");
        }
        assert!(g.take_off(0) && !g.take_off(5));
        assert!(row(&g, LUCIA, Screen::Doors, Act::ForgetCode), "hers is the first one now");
    }

    #[test]
    fn the_third_wrong_code_in_a_row_shocks() {
        let (mut g, mut m) = (full(), Menu::default());
        let write = |m: &mut Menu, g: &mut Gang, code: &str| {
            if m.screen().is_none() {
                m.open_keypad(1, Then::Pass);
            }
            code.bytes().filter_map(|d| m.write_digit(d - b'0', 1, g)).last()
        };
        assert_eq!(write(&mut m, &mut g, "1111"), None);
        assert_eq!(m.message.as_ref().unwrap().text, "Wrong code");
        // Leaving and coming back does not start over.
        m.close();
        assert_eq!(write(&mut m, &mut g, "1111"), None);
        assert!(m.message.as_ref().unwrap().text.contains("One more"));
        assert_eq!((write(&mut m, &mut g, "1111"), m.screen()), (Some(Request::Shock(1)), None));
        // The count starts over after the shock, and after the right one.
        assert_eq!([(); 2].map(|_| write(&mut m, &mut g, "2222")), [None, None]);
        assert_eq!(write(&mut m, &mut g, "0074"), Some(Request::Typed(1, Then::Pass)));
        assert_eq!([(); 2].map(|_| write(&mut m, &mut g, "2222")), [None, None]);
        assert_eq!(write(&mut m, &mut g, "2222"), Some(Request::Shock(1)));
    }

    #[test]
    fn products_change_only_to_the_ones_the_gang_can_make() {
        let (mut g, mut m, mut money) = (full(), opened(Screen::Business), Money(0));
        m.press(Button::Right, &mut g, &mut money);
        assert_eq!(g.makes, 0);
        m.press(Button::Left, &mut g, &mut money);
        assert_eq!(g.makes, 2);
        g.owners = [LOCALS; 40];
        g.makes = 0;
        m.press(Button::Right, &mut g, &mut money);
        assert!(g.makes == 0 && m.message.is_some());
    }

    #[test]
    fn the_page_of_someone_who_died_closes() {
        let (mut g, mut m) = (full(), opened(Screen::Crew));
        m.go(Screen::Member(11));
        m.go(Screen::Gun(11));
        g.crew.remove(11);
        m.check(&g);
        assert_eq!(m.screen(), Some(Screen::Crew));
    }

    #[test]
    fn a_message_leaves_by_itself() {
        let mut m = opened(Screen::Home);
        m.say("x", true);
        assert!(!m.update(3.0) && m.update(1.1) && m.message.is_none() && !m.update(1.0));
        for i in 0..20 {
            m.hear(Line { who: "Rico".into(), text: i.to_string() });
        }
        assert_eq!((m.chat.len(), m.chat[0].text.as_str()), (KEEPS, "8"));
    }

    #[test]
    fn the_keyboard_walks_through_every_key() {
        speak(Lang::Brazilian);
        let mut m = opened(Screen::Name);
        let mut seen = std::collections::BTreeSet::from([0]);
        for _ in 0..7 {
            for _ in 0..10 {
                m.move_on_keyboard(Button::Right);
                seen.insert(m.cursor());
            }
            m.move_on_keyboard(Button::Down);
            seen.insert(m.cursor());
        }
        assert_eq!(seen.len(), 53);
        assert_eq!(m.cursor(), 0);
        for b in [Button::Up, Button::Up, Button::Up] {
            m.move_on_keyboard(b);
        }
        assert_eq!(m.cursor(), 43);
    }
}
