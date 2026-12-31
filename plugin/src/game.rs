//! The mod, frame by frame: joins the rules of the gang, the screens and the game. What goes on in the world is in
//! `street.rs`.

use crate::bridge::{Bridge, Id, Image, Save, DELIVERY, V3};
use crate::bare::Bare;
use crate::cars::Cars;
use crate::cast::{Actor, Cast};
use crate::closeup::{Closeup, Hand};
use crate::controls::{ARROWS, DISABLE, LETTERS, PHONE};
use crate::crew::Crew;
use crate::doors::Doors;
use crate::lights::Lights;
use crate::focus::Focus;
use crate::glass::{in_hand, Glass, Route};
use crate::heist::Heist;
use crate::keys::{Key, Keys, Pad};
use crate::language::Language;
use crate::lines::Lines;
use crate::marks::Marks;
use crate::official::Official;
use crate::placard::Placards;
use crate::placing::{Placing, Seek};
use crate::phone::{Forgotten, HomeIcon, Locks, Lowering, Reopening, Then};
use crate::pocket::{Opened, Pocket};
use crate::prompts::{distance, Prompts};
use crate::props::Props;
use crate::recruits::Recruits;
use crate::screen::{Display, Scene};
use crate::street::Turned;
use crate::talk::Talk;
use crate::thread::Worker;
use crate::typing::{Digits, Typing};
use crate::wardrobe::Wardrobe;
use crate::war::{Side, War};
use crate::way::Way;
use std::time::Instant;
use vicecrew_core::data::{RIDES, WEAPONS};
use vicecrew_core::figures::app_icon;
use vicecrew_core::gang::{Attack, Gang, Order, Thing};
use vicecrew_core::keypad::Then as For;
use vicecrew_core::lang::{self, t};
use vicecrew_core::menu::{Balances, Button, Here, Menu, Request, Screen};
use vicecrew_core::painting::{Hints, Viewport};
use vicecrew_core::places::PLACES;
use vicecrew_core::news::Line;
use vicecrew_core::{storage, turf};

pub const SAVE_KEY: &str = "vicecrew";
/// Seconds of the symbol on the glass before asking for the painting of the app, which takes about 0.1 s more to
/// arrive: that makes about 0.6 s, as in the game.
const SYMBOL: f64 = 0.5;
/// The mod sees a key go up at once, and the game only when it reads its messages. Seconds the actions stay disabled after
/// that: without them the Back that closes a screen made the character crouch.
const LET_GO: f64 = 0.2;
/// Seconds until the app opens without the symbol, if VISE gives no image for it.
const NO_SYMBOL: f64 = 1.5;
/// The player walked away from the open screen.
const RELEASED: f32 = 4.0;
/// A frame in which the mod goes over this freezes the game visibly: the log says what took long, up to this many
/// times.
const SLOW: f64 = 5.0;
const SLOW_LINES: u32 = 40;

pub struct Mod {
    pub(crate) p: Bridge,
    pub(crate) now: f64,
    frame: Option<i32>,
    keys: Keys,
    typing: Typing,
    digits: Digits,
    display: Display,
    pub(crate) prompts: Prompts,
    pub(crate) marks: Marks,
    pub(crate) official: Official,
    pub(crate) placards: Placards,
    pub(crate) wardrobe: Wardrobe,
    pub(crate) focus: Focus,
    pub(crate) lines: Lines,
    pub(crate) props: Props,
    pub(crate) with_props: bool,
    pub(crate) menu: Menu,
    pub(crate) gang: Option<Gang>,
    generation: Option<u64>,
    saved: String,
    pub(crate) save_at: f64,
    clock: Option<i64>,
    pub(crate) pocket: Pocket,
    balances: Balances,
    opened_where: V3,
    pub(crate) placing: Option<Placing>,
    pub(crate) seeking: Option<Seek>,
    /// The piece of furniture close to the player whose button shows.
    pub(crate) lit: Option<Thing>,
    pub(crate) icon: Option<Image>,
    app: Option<u32>,
    /// The app took over the phone's home screen.
    phone: bool,
    /// The symbol on the glass: when the app opened and when the symbol appeared.
    splash: Option<(f64, Option<f64>)>,
    locks: Locks,
    /// The app's icon on the phone's home screen.
    home: HomeIcon,
    reopening: Reopening,
    forgotten: Forgotten,
    /// The player was told in this session that the app is on another page of the phone, and when to see if it is.
    told_page: bool,
    page_due: f64,
    glass: Glass,
    lowering: Option<Lowering>,
    /// How many times the player pressed Back inside the app, and the last one.
    back_presses: (u32, f64),
    pub(crate) language: Language,
    hints: Hints,
    pub(crate) repaint: bool,
    /// After closing, the game still does not receive the buttons the player is letting go of.
    pub(crate) is_releasing: bool,
    let_go_at: f64,
    screen_size: (f32, f32),
    // The world.
    pub(crate) cast: Cast,
    pub(crate) crew: Crew,
    pub(crate) cars: Cars,
    pub(crate) bare: Bare,
    pub(crate) recruits: Recruits,
    pub(crate) talk: Talk,
    pub(crate) war: Option<War>,
    /// A mission of the story is going on: the gang waits.
    pub(crate) on_mission: bool,
    /// Since when an attack goes on without the player.
    pub(crate) alone: Option<f64>,
    /// Who the player is shooting at, outside a fight for a place, and until when it counts.
    pub(crate) target: Option<(Id, f64)>,
    /// The guards of a place of another gang who are after the player, when there is no war.
    pub(crate) angry: Vec<Actor>,
    /// Who else came after the player or after who goes with them, and until when each one counts.
    pub(crate) grudges: Vec<(Id, f64)>,
    /// Until when the ones who go with the player answer to them, and the health the player had.
    pub(crate) answers_until: f64,
    /// The gang already answered the police: every officer who comes after them counts, until the police lets go.
    pub(crate) engaged: bool,
    pub(crate) answers_said: u32,
    /// Since when the player holds the button to give up, and until when they are taken as having done it.
    pub(crate) giving_up: Option<f64>,
    pub(crate) gave_up_until: f64,
    pub(crate) player_health: i32,
    pub(crate) heist: Heist,
    pub(crate) doors: Doors,
    pub(crate) lights: Lights,
    /// The camera in front of a keypad.
    pub(crate) closeup: Closeup,
    closeup_health: i32,
    hand: Hand,
    /// The first keypad was just put on this door, and since when it waits for a code.
    pub(crate) choosing: Option<(u8, f64)>,
    /// When the keypad of this door shocks the player; after that, when to look at how it went.
    pub(crate) shock: Option<(f64, Option<u8>)>,
    /// The route on the map to a place of the gang.
    pub(crate) way: Option<Way>,
    /// How many of the vehicles were already checked in this game.
    pub(crate) rides_seen: usize,
    pub(crate) swept: bool,
    // When the next time is for each thing that does not have to happen every frame.
    ui_due: f64,
    clock_due: f64,
    spots_due: f64,
    pub(crate) props_due: f64,
    phone_due: f64,
    balance_due: f64,
    here_due: f64,
    pub(crate) mission_due: f64,
    pub(crate) guards_due: f64,
    pub(crate) police_due: f64,
    /// The guards of the game who have just changed sides, and until when they are watched.
    pub(crate) converted: Vec<Turned>,
    pub(crate) heated_until: f64,
    pub(crate) target_due: f64,
    report_due: f64,
    cost: (f64, f64, u32),
    slow_frames: u32,
    /// When the part of the frame in progress began, and the slowest one so far with its milliseconds.
    part: (Instant, &'static str, f64),
    /// How many functions already had their first use.
    warmed: u8,
}

impl Mod {
    pub fn new(p: Bridge) -> Self {
        let keys = Keys::default();
        let hints = keys.hints();
        Mod {
            p,
            now: 0.0,
            frame: None,
            keys,
            typing: Typing::default(),
            digits: Digits::default(),
            display: Display::new(),
            prompts: Prompts::default(),
            marks: Marks::default(),
            official: Official::default(),
            placards: Placards::default(),
            wardrobe: Wardrobe::default(),
            focus: Focus::default(),
            lines: Lines::default(),
            props: Props::default(),
            with_props: false,
            menu: Menu::default(),
            gang: None,
            generation: None,
            saved: String::new(),
            save_at: 0.0,
            clock: None,
            pocket: Pocket::default(),
            balances: Balances::default(),
            opened_where: [0.0; 3],
            placing: None,
            seeking: None,
            lit: None,
            icon: None,
            app: None,
            phone: false,
            splash: None,
            locks: Locks::default(),
            home: HomeIcon::default(),
            reopening: Reopening::default(),
            forgotten: Forgotten::default(),
            told_page: false,
            page_due: 0.0,
            glass: Glass::default(),
            lowering: None,
            back_presses: (0, 0.0),
            language: Language::default(),
            hints,
            repaint: false,
            is_releasing: false,
            let_go_at: 0.0,
            screen_size: (1920.0, 1080.0),
            cast: Cast::default(),
            crew: Crew::default(),
            cars: Cars::default(),
            bare: Bare::default(),
            recruits: Recruits::default(),
            talk: Talk::default(),
            war: None,
            on_mission: false,
            alone: None,
            target: None,
            angry: Vec::new(),
            grudges: Vec::new(),
            answers_until: 0.0,
            engaged: false,
            answers_said: 0,
            giving_up: None,
            gave_up_until: 0.0,
            player_health: 0,
            heist: Heist::default(),
            doors: Doors::default(),
            lights: Lights::default(),
            closeup: Closeup::default(),
            closeup_health: 0,
            hand: Hand::default(),
            choosing: None,
            shock: None,
            way: None,
            rides_seen: 0,
            swept: false,
            ui_due: 0.0,
            clock_due: 0.0,
            spots_due: 0.0,
            props_due: 0.0,
            phone_due: 0.0,
            balance_due: 0.0,
            here_due: 0.0,
            mission_due: 0.0,
            guards_due: 0.0,
            police_due: 0.0,
            converted: Vec::new(),
            heated_until: 0.0,
            target_due: 0.0,
            report_due: 60.0,
            cost: (0.0, 0.0, 0),
            slow_frames: 0,
            part: (Instant::now(), "nothing", 0.0),
            warmed: 0,
        }
    }

    pub fn gang(&self) -> Option<&Gang> {
        self.gang.as_ref()
    }
    /// Only the tests touch it from outside.
    pub fn gang_mut(&mut self) -> Option<&mut Gang> {
        self.gang.as_mut()
    }
    pub fn screen(&self) -> Option<Screen> {
        self.menu.screen()
    }
    pub fn menu(&self) -> &Menu {
        &self.menu
    }
    /// The symbol is still on the glass.
    pub fn is_opening(&self) -> bool {
        self.splash.is_some()
    }
    pub fn balances(&self) -> Balances {
        self.balances
    }
    pub fn message(&self) -> Option<&str> {
        self.menu.message.as_ref().map(|r| r.text.as_str())
    }
    /// The player is robbing a place of the game, with someone of the gang along.
    pub fn is_robbing(&self) -> bool {
        self.heist.is_on()
    }
    pub fn is_placing(&self) -> bool {
        self.placing.is_some() || self.seeking.is_some()
    }
    pub fn props_ready(&self) -> usize {
        self.props.ready()
    }
    /// Only the tests are in a hurry.
    pub fn props_soon(&mut self) {
        self.props_due = 0.0;
    }
    pub fn cast(&self) -> &Cast {
        &self.cast
    }
    pub fn cars(&self) -> &Cars {
        &self.cars
    }
    pub fn war(&self) -> Option<&War> {
        self.war.as_ref()
    }
    /// Once, on the way in: puts the mod in the way of the texts of the map.
    pub fn listen(&mut self) {
        self.placards.listen(&self.p);
    }
    pub fn bridge(&self) -> &Bridge {
        &self.p
    }
    pub fn doors(&self) -> &Doors {
        &self.doors
    }
    /// The camera of the mod is on a keypad.
    pub fn is_close_up(&self) -> bool {
        self.closeup.is_on()
    }
    pub fn is_painting(&self) -> bool {
        self.display.is_painting()
    }
    /// Where the app shows on the phone; empty when it is closed.
    pub fn route(&self) -> Option<Route> {
        self.glass.route()
    }
    /// The pad the drawings on the screen are for; empty for the keyboard.
    pub fn pad(&self) -> Option<Pad> {
        self.keys.pad
    }
    pub fn is_lowering(&self) -> bool {
        self.lowering.is_some()
    }
    pub(crate) fn on_phone(&self) -> bool {
        self.menu.screen().is_some_and(Screen::on_phone)
    }
    /// Nothing open: the prompts work and the app can open.
    pub(crate) fn idle(&self) -> bool {
        self.menu.screen().is_none() && !self.is_placing() && self.lowering.is_none()
    }

    /// From here on the slow questions to Windows go to a thread of their own. False if there is none to be had.
    pub fn work_apart(&mut self) -> bool {
        self.keys.worker = Worker::new();
        self.keys.worker.is_some()
    }

    /// One VISE tick. The game may call more than once in the same frame: only the first one counts.
    pub fn update(&mut self, dt: f64) {
        let start = Instant::now();
        self.now += dt.clamp(0.0, 1.0);
        let frame = self.p.frame();
        if frame.is_none() || frame == self.frame {
            return;
        }
        self.frame = frame;
        lang::set(self.language.locale.clone());
        self.part = (start, "nothing", 0.0);
        self.step_frame(dt.clamp(0.0, 1.0) as f32);
        self.done("the rest");
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        self.cost = (self.cost.0 + ms, self.cost.1.max(ms), self.cost.2 + 1);
        let g = self.p.spent.take();
        if ms >= SLOW && self.slow_frames < SLOW_LINES {
            self.slow_frames += 1;
            let which = if g.which == DELIVERY { "the delivery of an image".into() } else { format!("{:016X}", g.which) };
            self.p.log_line(&format!("slow frame: {ms:.1} ms; the slowest part, {}, took {:.1} ms; {:.1} ms in {} calls; the largest, {which}, took {:.1} ms", self.part.1, self.part.2, g.ms, g.calls, g.largest));
        }
        self.report();
    }
    /// A part of the frame is over: the slowest one goes to the log when the frame is slow.
    pub(crate) fn done(&mut self, what: &'static str) {
        let now = Instant::now();
        let ms = (now - self.part.0).as_secs_f64() * 1000.0;
        self.part.0 = now;
        if ms > self.part.2 {
            (self.part.1, self.part.2) = (what, ms);
        }
    }

    pub(crate) fn turn(now: f64, when: &mut f64, each: f64) -> bool {
        let yes = now >= *when;
        if yes {
            *when = now + each;
        }
        yes
    }

    fn step_frame(&mut self, dt: f32) {
        let now = self.now;
        self.keys.tend(&self.p);
        self.done("the keys");
        if Self::turn(now, &mut self.ui_due, 0.5) && self.p.has_ui() && self.p.first_time(3) {
            self.p.log_line("VISE screens ready");
        }
        if self.language.tend(&self.p, now) {
            lang::set(self.language.locale.clone());
            self.talk.restart(&self.p);
            self.repaint = true;
        }
        self.done("the language");
        // The save is looked at before each round of prompts: the ones placed between the game loading and the mod
        // noticing would be doubled.
        let places = Self::turn(now, &mut self.spots_due, 0.25);
        if places {
            self.check_save();
        }
        self.done("the save");
        self.locks.update(&self.p, now, self.is_releasing);
        self.glass.update(&self.p, now);
        self.marks.update(&self.p);
        self.official.update(&self.p, now);
        self.done("the map");
        let player = self.p.player_ped().and_then(|h| Some((h, self.p.pos(h)?)));
        let (Some((who, pos)), true) = (player, self.gang.is_some()) else {
            self.drop_everything();
            return;
        };
        self.warm_up(pos);
        self.tend_mission();
        self.pass_time();
        if let Some(before) = self.pocket.verify(&self.p, now) {
            self.gang = Some(*before);
            self.menu.say(t("The payment did not go through. Nothing changed"), false);
            self.repaint = true;
        }
        let interior = self.p.interior_of(who);
        self.done("the hours");
        self.tend_phone(who, pos);
        self.done("the phone");
        self.tend_lowering(who, pos);
        self.done("what comes after the phone");
        #[cfg(feature = "rehearsal")]
        {
            self.rehearse();
            self.done("the orders of the rehearsal");
        }
        self.tend_world(who, pos, interior, places);
        self.done("the world");
        if self.menu.screen().is_some() && Self::turn(now, &mut self.here_due, 0.5) {
            self.look_around(who, pos, interior);
        }
        let page = self.menu.screen();
        self.handle_input(dt, who, pos);
        self.tend_closeup(who);
        self.done("the page");
        if self.menu.screen() != page {
            // Another page may depend on other things around the player.
            self.here_due = 0.0;
        }
        self.tell_the_phone();
        self.draw();
        self.done("the drawing");
        self.save_now();
    }

    /// The first use of a function can be expensive: one goes per frame, as soon as the save loads, and the log says
    /// which one is heavy.
    fn warm_up(&mut self, pos: V3) {
        const OFF_MAP: V3 = [40_000.0, 40_000.0, 0.0];
        let m = crate::bridge::mm3_64("prop_am_pallet_01a");
        match self.warmed {
            0 => drop(self.p.ground(pos)),
            1 => drop(self.p.interior_at(pos)),
            2 => drop(self.p.model_exists(m)),
            3 => drop(self.p.find_first(m, pos, 1.0)),
            4 => drop(self.p.create(m, OFF_MAP)),
            5 => drop(self.p.free_spot(pos)),
            6 => drop(self.p.in_view(pos, 1.0)),
            _ => return,
        }
        self.warmed += 1;
    }

    // Save and time ----------------------------------------------------------------------------------------------------

    fn check_save(&mut self) {
        let mut data = Vec::new();
        let (generation, has) = match self.p.save_read(SAVE_KEY, &mut data) {
            Save::Outside => return,
            Save::Empty(g) => (g, Some(false)),
            Save::Has(g) => (g, Some(true)),
            Save::NotRead(g) => (g, None),
        };
        if self.generation == Some(generation) {
            return;
        }
        self.generation = Some(generation);
        // Another game loaded: nothing from before counts anymore.
        self.close();
        self.closeup.end(&self.p, None);
        self.hand = Hand::default();
        self.prompts.forget();
        self.focus.forget(&self.p);
        self.lines.forget(&self.p);
        self.props.want(self.now, Vec::new());
        self.with_props = false;
        self.props_due = self.now + 2.0;
        self.pocket.forget();
        self.clock = None;
        self.saved.clear();
        self.leave_world(true);
        self.fresh_menu();
        if self.keys.worker.is_some() {
            // So that the first screen already has them.
            self.keys.verify(&self.p, self.now);
        }
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        self.gang = match has {
            Some(true) => match storage::read_from(&data) {
                Some(mut g) => {
                    self.p.log_line(&format!("save {generation}: {:?}, {} people, {} places, cash {}, headquarters {:?}", g.call(), g.crew.len(), g.turf(), g.cash, g.hq.map(|h| h.place)));
                    self.saved = String::from_utf8_lossy(&data).into_owned();
                    let who = g.crew.first().map_or(g.call(), |m| m.call()).to_string();
                    if storage::was_in_a_home(&data) {
                        self.p.log_line("the headquarters was in a home of the player, which is not possible anymore: another one has to be chosen");
                        self.menu.hear(Line { who: who.clone(), text: t("A home is no good as headquarters anymore. Choose one of the places on the map: our money, product and people are safe.").into() });
                    }
                    let out = turf::tidy(&mut g);
                    if !out.is_empty() {
                        self.p.log_line(&format!("outside the ground of the headquarters, to be placed again: {}", out.join(", ")));
                        self.menu.hear(Line { who, text: t("Some things were outside the headquarters' territory. Choose their place again in Headquarters.").into() });
                    }
                    Some(g)
                }
                None => {
                    // It does not start over what it did not understand.
                    self.p.log_line(&format!("save {generation}: the data of the gang is no good ({} letters); the mod stays stopped", data.len()));
                    self.p.notify(t("Gang stopped"), t("The data of the gang in this save could not be read."), 0);
                    None
                }
            },
            Some(false) => {
                self.p.log_line(&format!("save {generation}: no gang yet"));
                Some(Gang::new(seed))
            }
            None => {
                self.p.log_line(&format!("save {generation}: the game loaded before the mod asked for the data; the mod stays stopped"));
                self.p.notify(t("Gang stopped"), t("Load the saved game once more."), 0);
                None
            }
        };
    }

    fn save_now(&mut self) {
        if self.now < self.save_at {
            return;
        }
        self.save_at = self.now + 5.0;
        // Another save may have come in since the last look: then what is in hand is not its own.
        self.check_save();
        let (Some(e), Some(g)) = (&self.gang, self.generation) else { return };
        let t = storage::write_text(e);
        if t != self.saved && self.p.save_write(SAVE_KEY, g, &t) {
            self.saved = t;
        }
    }

    fn pass_time(&mut self) {
        if !Self::turn(self.now, &mut self.clock_due, 0.5) {
            return;
        }
        let Some(m) = self.p.minutes() else { return };
        let Some(before) = self.clock.replace(m) else { return };
        let passed = (m - before).rem_euclid(1440);
        // More than half a day at once is the clock going back, not a night of sleep. In a mission the gang waits.
        if passed == 0 || passed > 720 || self.on_mission {
            return;
        }
        let Some(g) = &mut self.gang else { return };
        let news = g.skip_ahead(passed);
        self.repaint = true;
        self.announce(news);
    }

    // Open and close ---------------------------------------------------------------------------------------------------

    pub(crate) fn open(&mut self, t: Screen, who: Id, pos: V3) {
        self.keys.verify(&self.p, self.now);
        self.menu.open(t);
        self.opened_where = pos;
        let interior = self.p.interior_of(who);
        self.look_around(who, pos, interior);
        self.start_screen();
    }

    /// Where the player is, for the pages.
    fn look_around(&mut self, who: Id, pos: V3, interior: i32) {
        let driving = self.gang.as_ref().and_then(|g| self.cars.driven_by(&self.p, who, &g.rides));
        let heading = self.p.heading(who).unwrap_or(0.0);
        // Only on the page that delivers: looking around has a cost.
        let delivers = matches!(self.menu.screen(), Some(Screen::Vehicle(i)) if self.gang.as_ref().and_then(|g| g.rides.get(i as usize)).is_some_and(|o| o.spot.is_none()));
        let outside = match (self.menu.screen(), &self.gang) {
            (Some(Screen::Door(i)), Some(g)) => self.doors.side_of(&g.doors, i as usize, pos),
            _ => None,
        };
        let here = Here {
            pos,
            heading,
            indoors: interior != 0,
            driving,
            blocked: delivers && interior == 0 && !crate::cars::has_room_ahead(&self.p, who, pos, heading),
            at_door: self.doors.bare().is_some(),
            outside,
            who: self.p.character(),
        };
        // Walking a few steps does not change what a page says.
        let same = self.menu.here.is_some_and(|h| Here { pos: here.pos, heading: here.heading, ..h } == here && distance(h.pos, here.pos) < 2.0);
        self.menu.here = Some(here);
        self.repaint |= !same;
    }

    pub(crate) fn start_screen(&mut self) {
        self.keys.restart();
        self.display.clear_all();
        self.repaint = true;
        self.balance_due = 0.0;
        self.is_releasing = false;
        self.prompts.remove_all(&self.p);
        self.focus.hide(&self.p);
        self.lines.hide(&self.p);
        if let Some(t) = self.p.resolution() {
            self.screen_size = t;
        }
    }

    pub(crate) fn close(&mut self) {
        if !self.idle() {
            self.is_releasing = true;
            self.let_go_at = self.now + LET_GO;
        }
        self.menu.close();
        self.splash = None;
        (self.placing, self.seeking) = (None, None);
        if let Some(mut a) = self.lowering.take() {
            a.release(&self.p);
        }
        self.display.clear_all();
        self.drop_phone();
        self.spots_due = 0.0;
    }

    /// The phone belongs to the game again: its screen, the glass and, as soon as the player lets go of the key, the
    /// button presses.
    fn drop_phone(&mut self) {
        if !std::mem::take(&mut self.phone) {
            return;
        }
        self.glass.close(&self.p);
        if let Some(a) = self.app {
            self.p.app_on_screen(a, false);
        }
        self.locks.presses_held(&self.p);
        self.p.log_line(&format!("ViceCrew closed: {} Back from the player, {} taken from the phone by VISE", self.back_presses.0, self.locks.backs));
        self.locks.release_soon(self.now);
    }

    /// The player is not playing: loading screen, main menu.
    fn drop_everything(&mut self) {
        if !self.idle() {
            self.close();
        }
        self.closeup.end(&self.p, None);
        self.is_releasing = false;
        self.clock = None;
        self.end_war_by_rules();
        self.leave_icon();
        self.focus.rest(&self.p, self.now);
        self.lines.tend(&self.p, self.now, &[]);
    }

    /// The phone's Accept belongs to the game again.
    fn leave_icon(&mut self) {
        self.home.look(&self.p, None, 0);
        self.locks.watch_icon(&self.p, false);
    }

    fn tend_phone(&mut self, who: Id, pos: V3) {
        if self.icon.is_none() && Self::turn(self.now, &mut self.phone_due, 1.0) {
            let t = app_icon();
            self.icon = self.p.image("vicecrew_app", t.w, t.h, &t.px);
        }
        let Some(icon) = self.icon else { return };
        if self.app.is_none() {
            if !Self::turn(self.now, &mut self.phone_due, 1.0) {
                return;
            }
            self.app = self.p.app("vicecrew", "ViceCrew", icon.key_hash);
            if self.app.is_some() {
                self.p.log_line("ViceCrew app on the phone");
            }
        }
        let Some(a) = self.app else { return };
        let is_free = self.idle();
        let at_home = (is_free && !self.is_releasing && (self.p.phone_open() || self.forgotten.is_on())).then(|| self.keys.down(&self.p, self.now));
        self.forgotten.tend(&self.p, self.now, who, at_home, self.on_phone(), a);
        let is_open = self.p.phone_open() || self.forgotten.is_on();
        self.reopening.tend(&self.p, &mut self.keys, self.now, who, is_open, is_free);
        if !is_open {
            if self.on_phone() {
                // Close to a Back press, it means its lock did not hold the phone.
                let (n, at) = self.back_presses;
                let back = if n > 0 { format!("{:.2} s after the last Back", self.now - at) } else { "without any Back".into() };
                self.p.log_line(&format!("the phone closed with ViceCrew open at {:?}, {back}", self.menu.screen()));
                self.close();
                self.locks.release(&self.p);
            }
            self.leave_icon();
            return;
        }
        let was_highlighted = self.home.is_ours();
        // With the home screen lost, what VISE said last is old.
        let screen = self.p.home_screen().filter(|_| !self.forgotten.is_on());
        let is_highlighted = self.home.look(&self.p, screen.as_ref(), a) || self.forgotten.on_ours();
        if is_highlighted && !was_highlighted {
            self.keys.verify(&self.p, self.now);
        }
        // Asking uses up the request: one that arrives with something else open is not left for later.
        let mut opened_by = self.p.app_opened(a).then_some("VISE");
        if self.locks.watch_icon(&self.p, is_highlighted && self.idle()) {
            opened_by = Some("the icon");
        }
        if let Some(down) = at_home {
            if self.home.is_pressed(down) && opened_by.is_none() && !self.forgotten.is_elsewhere() && in_hand(&self.p, who) {
                opened_by = Some("the key, with the icon forgotten by VISE");
            }
        }
        if self.forgotten.is_pressed() {
            opened_by = opened_by.or(Some("the key, with the home screen lost by VISE"));
        }
        if self.forgotten.is_elsewhere() && opened_by.is_none() {
            self.tell_the_page();
        }
        if let Some(way) = opened_by.filter(|_| self.idle()) {
            if self.p.home_pages().is_some_and(|(at, _)| at > 0) {
                self.knows_the_page();
            }
            self.home.did_open();
            self.p.app_dot(a, false);
            // It has nowhere to be on, for VISE.
            if !self.forgotten.is_on() {
                self.p.app_on_screen(a, true);
            }
            self.phone = true;
            self.back_presses = (0, self.now);
            self.locks.hold(&self.p);
            self.locks.forget_presses(&self.p);
            self.glass.open(&self.p, self.now, who, pos);
            let first = if self.gang.as_ref().is_some_and(|g| g.founded) { Screen::Home } else { Screen::Start };
            self.open(first, who, pos);
            self.splash = Some((self.now, None));
            let [open, back, reminders] = self.locks.held().map(|t| if t { "locked" } else { "free" });
            self.p.log_line(&format!("ViceCrew open, by {way}; VISE's fixed place {:?}; on the phone, open {open}, back {back} and reminders {reminders}", self.p.phone_glass()));
        }
        if self.on_phone() {
            self.glass.tend(&self.p, self.now, who, pos);
        }
    }

    /// With other mods on the phone the app can end up on its second page, which nothing on the screen gives away: the player
    /// hears it once, unless they already opened the app from there.
    fn tell_the_page(&mut self) {
        let knows = self.told_page || self.gang.as_ref().is_some_and(|g| g.knows_page);
        if knows || !self.idle() || self.on_mission || !Self::turn(self.now, &mut self.page_due, 0.5) {
            return;
        }
        // Without another page, the app only waits for the phone to open again.
        if self.p.home_pages().is_some_and(|(at, all)| at + 1 < all) {
            self.p.subtitle(t("ViceCrew is on the next page of the phone. Go down past the last row"), 7000);
            self.p.log_line("phone: the app is on the next page; the player was told");
            self.knows_the_page();
        }
    }
    fn knows_the_page(&mut self) {
        self.told_page = true;
        if let Some(g) = self.gang.as_mut().filter(|g| g.founded && !g.knows_page) {
            (g.knows_page, self.save_at) = (true, 0.0);
        }
    }

    /// A new message for the player shows as a dot on the app, if they are not looking at it.
    pub(crate) fn dot(&mut self) {
        if let (Some(a), false) = (self.app, self.on_phone()) {
            self.p.app_dot(a, true);
        }
    }

    /// What opens outside the phone waits for it to go away: the screens disable the controls that would put it away.
    fn tend_lowering(&mut self, who: Id, pos: V3) {
        let back = self.keys.of_player(Key::Back);
        let Some(a) = &mut self.lowering else { return };
        if !a.update(&self.p, self.now, who, back) {
            return;
        }
        let then = a.then;
        self.lowering = None;
        self.locks.release(&self.p);
        match then {
            Then::Full(screen) => self.open(screen, who, pos),
            Then::Place(thing, all) => self.start_placing(thing, all, who, pos),
        }
    }
    fn after_the_phone(&mut self, then: Then, who: Id, pos: V3) {
        if self.p.phone_open() || self.forgotten.is_on() {
            self.close();
            // Back has to reach the phone; the Accept the player is still holding must not.
            self.locks.release_back(&self.p);
            self.lowering = Some(Lowering::new(then, self.now, self.forgotten.is_on()));
            return;
        }
        match then {
            Then::Full(screen) => self.open(screen, who, pos),
            Then::Place(thing, all) => self.start_placing(thing, all, who, pos),
        }
    }

    // The player at the controls ---------------------------------------------------------------------------------------

    fn handle_input(&mut self, dt: f32, who: Id, pos: V3) {
        if self.lowering.is_some() {
            // The app is already closed and the phone still in hand: the highlight of the home screen stays where it is.
            ARROWS.iter().for_each(|a| self.p.disable_control(*a));
            return;
        }
        let with_menu = self.menu.screen().is_some();
        if !with_menu && !self.is_placing() && !self.is_releasing {
            return;
        }
        let on_phone = self.on_phone();
        let is_writing = self.menu.screen() == Some(Screen::Name);
        if is_writing && self.keys.typing.is_none() {
            self.typing = Typing::default();
        }
        self.keys.typing = is_writing.then_some(self.typing.is_typing);
        // Before the mod disables them: a disabled action no longer says that its button is down.
        let mut presses = self.keys.update(&self.p, self.now);
        for a in DISABLE {
            if !(on_phone && a == PHONE) || is_writing {
                self.p.disable_control(a);
            }
        }
        if is_writing {
            LETTERS.iter().for_each(|a| self.p.disable_control(*a));
        }
        if !on_phone {
            // The keys of the menu are the player's, and the game has many actions on each: the Left Ctrl of Back has 16.
            crate::keys::menu_actions().for_each(|a| self.p.only_for(a));
            self.p.hush_prompts();
        }
        if on_phone || self.p.phone_open() || self.forgotten.is_on() {
            // Also behind a window of the mod, and until the keys are let go of: the highlight of the home screen stays.
            ARROWS.iter().for_each(|a| self.p.disable_control(*a));
        }
        if self.is_releasing {
            if self.keys.any_down() {
                self.let_go_at = self.now + LET_GO;
            }
            self.is_releasing = self.now < self.let_go_at;
            return;
        }
        if on_phone {
            for (t, did_hear) in self.locks.presses_held(&self.p) {
                if did_hear && self.keys.missed(t, self.now) {
                    self.p.log_once(0x9B0 + t as u64, &format!("pad: {t:?} heard only by the phone"));
                    presses[t as usize] = true;
                }
            }
        }
        let hints = self.keys.hints();
        if hints != self.hints {
            self.hints = hints;
            self.repaint = true;
        }
        if self.seeking.is_some() {
            self.seek(who, pos);
            return;
        }
        if self.placing.is_some() {
            self.nudge(presses, who, pos);
            return;
        }
        if !on_phone && distance(pos, self.opened_where) > RELEASED {
            self.close();
            return;
        }
        if on_phone && self.keys.just_pressed(Key::Extra, self.now) {
            self.glass.switch_to(&self.p, self.now);
        }
        if Self::turn(self.now, &mut self.balance_due, 1.0) {
            let s = self.pocket.balances(&self.p, self.now);
            self.repaint |= s != self.balances;
            (self.balances, self.menu.balances) = (s, s);
        }
        self.repaint |= self.menu.update(dt);
        if is_writing {
            // An arrow takes the player out of typing: Space presses the highlighted key again.
            if [Key::Up, Key::Down, Key::Left, Key::Right].iter().any(|t| presses[*t as usize]) {
                self.typing.is_typing = false;
            }
            for c in self.typing.update(&self.p, self.now) {
                self.menu.type_text(c);
                self.repaint = true;
            }
        }
        if let Some(Screen::Keypad(door)) = self.menu.screen() {
            if let (Some(digit), Some(g)) = (self.digits.update(&self.p), &mut self.gang) {
                let request = self.menu.write_digit(digit, door, g);
                self.repaint = true;
                if let Some(r) = request {
                    self.let_go_of_the_key();
                    self.obey(r, who, pos);
                    return;
                }
            }
        }
        const BUTTONS: [(Key, Button); 10] = [
            (Key::Up, Button::Up),
            (Key::Down, Button::Down),
            (Key::Left, Button::Left),
            (Key::Right, Button::Right),
            (Key::TabLeft, Button::TabLeft),
            (Key::TabRight, Button::TabRight),
            (Key::Alt, Button::Alt),
            (Key::Extra, Button::Extra),
            (Key::Back, Button::Back),
            (Key::Accept, Button::Accept),
        ];
        // With the symbol on the glass, only Back: nobody picks what they cannot see yet.
        let is_opening = self.is_opening();
        let Some((_, b)) = BUTTONS.iter().find(|(t, b)| presses[*t as usize] && (!is_opening || *b == Button::Back)) else { return };
        if on_phone && *b == Button::Back {
            self.back_presses = (self.back_presses.0 + 1, self.now);
        }
        let Some(g) = &mut self.gang else { return };
        let before = g.clone();
        let mut pocket = Opened { p: &self.p, pocket: &mut self.pocket, now: self.now, before: &before };
        if is_writing && *b == Button::Accept && self.typing.is_typing {
            self.menu.done_typing(g);
        }
        let request = self.menu.press(*b, g, &mut pocket);
        self.repaint = true;
        if before.code.is_none() && g.code.is_some() {
            self.p.subtitle(t("Code saved. The phone shows it, in Headquarters"), 5000);
        }
        if *g != before {
            self.save_at = 0.0;
            self.balance_due = 0.0;
            self.props_due = self.props_due.min(self.now + 0.1);
        }
        if let Some(r) = request {
            if matches!(r, Request::Close | Request::Typed(..) | Request::Shock(_)) && !on_phone {
                self.let_go_of_the_key();
            }
            self.obey(r, who, pos);
        }
    }

    /// The press already emptied the menu, so close() finds nothing open: the key still has to be let go of.
    fn let_go_of_the_key(&mut self) {
        self.is_releasing = true;
        self.let_go_at = self.now + LET_GO;
    }

    fn obey(&mut self, r: Request, who: Id, pos: V3) {
        self.p.log_line(&format!("asked on the screen: {r:?}"));
        match r {
            Request::Close => self.close(),
            Request::Full(screen) => self.after_the_phone(Then::Full(screen), who, pos),
            Request::Place(thing, all) => self.after_the_phone(Then::Place(thing, all), who, pos),
            Request::Way(to) => {
                if self.on_mission {
                    self.menu.say(t("Not now"), false);
                    return;
                }
                self.show_the_way(to);
            }
            Request::Attack(place) => {
                let Some(g) = &self.gang else { return };
                let by = g.owners[place as usize];
                if self.war.is_some() || self.on_mission || by as usize >= vicecrew_core::data::FACTIONS.len() || !turf::of_place(place).holds(pos) {
                    self.menu.say(t("Not now"), false);
                    return;
                }
                self.war = Some(War::new(&self.p, self.now, Side::Attack, by, place, g));
                self.crew.alarm();
                self.close();
            }
            Request::Scout => {
                if self.on_mission || self.war.is_some() {
                    self.menu.say(t("Not now"), false);
                } else {
                    self.recruits.scout(&self.p, self.now, &mut self.cast);
                    self.menu.say(t("Word is out. Look at the map"), true);
                }
            }
            Request::Drives(owned) => self.sell_vehicle(owned),
            Request::GiveGun(w) => {
                let gun = &WEAPONS[w as usize];
                let given = self.p.give_gun(who, gun.hash, true);
                self.p.log_line(&format!("{} to the player: {given}", gun.name));
                if given {
                    self.p.hold_gun(who, gun.hash);
                    self.menu.say(t("In your hand"), true);
                } else {
                    // It goes back: nothing is lost.
                    if let Some(g) = &mut self.gang {
                        let n = &mut g.stock.guns[w as usize];
                        *n = n.saturating_add(1);
                    }
                    self.menu.say(t("You cannot carry one more of these"), false);
                }
            }
            Request::Bandage => {
                let (before, most) = (self.p.health(who), self.p.max_health(who));
                let good = before > 0 && before < most;
                if good {
                    self.p.set_health(who, most);
                } else if let Some(g) = &mut self.gang {
                    g.stock.medkits = g.stock.medkits.saturating_add(1);
                }
                self.p.log_line(&format!("a medkit for the player: health {before} of {most}, used: {good}"));
                self.menu.say(if good { t("You are well again") } else { t("You are not hurt") }, good);
            }
            Request::Fit => {
                let (good, text) = self.fit_keypad(who, pos);
                self.menu.say(text, good);
            }
            Request::Typed(door, then) => {
                self.close();
                self.follow_the_code(door, then);
            }
            Request::Shock(door) => {
                self.close();
                self.start_shock(door);
            }
            Request::Open(door) => {
                if self.doors.pass(self.now, door as usize, true) {
                    self.menu.say(t("It is open for you"), true);
                } else {
                    self.menu.say(t("Go up to this door"), false);
                }
            }
            Request::Disbanded => self.start_over(),
            Request::Ordered(Order::Report) | Request::Founded | Request::Renamed | Request::Left(_) => {}
            Request::Ordered(_) => self.crew.nobody_waits(),
        }
    }

    /// Marks the route to this point on the map.
    pub fn show_the_way(&mut self, to: V3) {
        // To the door of a place: the point the game has for it can be on the roof.
        let to = (0..PLACES.len()).find(|i| PLACES[*i].pos == to).map_or(to, |i| turf::door(i as u8));
        self.stop_the_way();
        self.way = Some(Way::new(self.now, to));
    }
    /// The gang was disbanded: nothing of it stays in the world. The vehicles do, because the game does not take them out.
    fn start_over(&mut self) {
        self.close();
        self.leave_world(false);
        self.cars.forget();
        self.props.want(self.now, Vec::new());
        self.with_props = false;
        // A payment of the old gang cannot bring it back.
        self.pocket.forget();
        self.stop_the_way();
        self.fresh_menu();
        self.save_at = 0.0;
        self.p.log_line("the gang was disbanded: everything starts over");
    }
    fn fresh_menu(&mut self) {
        let lacks = self.menu.lacks;
        self.menu = Menu::default();
        self.menu.lacks = lacks;
        self.talk.restart(&self.p);
    }

    // The keypad of a door ---------------------------------------------------------------------------------------------

    /// The camera goes to the keypad, and the player writes the code.
    pub(crate) fn open_keypad(&mut self, door: u8, then: For, who: Id, pos: V3) {
        let Some(pad) = self.doors.pad(door as usize, pos) else { return };
        self.keys.verify(&self.p, self.now);
        self.menu.open_keypad(door, then);
        self.opened_where = pos;
        self.digits = Digits::default();
        self.start_screen();
        self.closeup_health = self.p.health(who);
        let shows = self.closeup.show(&self.p, &pad, who);
        self.p.log_once(0x9E0 + shows as u64, &format!("in front of a keypad, with the camera on it: {shows}"));
    }
    /// The camera leaves with the keypad, whatever closed it. Nobody stays behind it while something happens to them.
    fn tend_closeup(&mut self, who: Id) {
        let types = matches!(self.menu.screen(), Some(Screen::Keypad(_) | Screen::Name));
        self.hand.tend(&self.p, self.now, who, types);
        if !matches!(self.menu.screen(), Some(Screen::Keypad(_))) {
            self.closeup.end(&self.p, Some(who));
            return;
        }
        let health = self.p.health(who);
        if health < self.closeup_health || self.p.is_dead(who) {
            self.close();
            self.closeup.end(&self.p, Some(who));
        }
        self.closeup_health = health;
    }

    // The screen -------------------------------------------------------------------------------------------------------

    /// The symbol stays a moment and gives way to the app. If it does not show, the app does not wait forever.
    fn advance_splash(&mut self) {
        let Some((did_open, last_seen)) = self.splash else { return };
        // Without the phone in hand there is still nowhere to see the symbol.
        if self.glass.is_waiting() {
            return;
        }
        let last_seen = last_seen.or((self.display.is_showing() && self.glass.in_sight()).then_some(self.now));
        self.splash = Some((did_open, last_seen));
        if last_seen.map_or(self.now - did_open >= NO_SYMBOL, |v| self.now - v >= SYMBOL) {
            self.splash = None;
            self.repaint = true;
            let took_long = last_seen.map_or("did not show".into(), |v| format!("on the glass in {:.2} s", v - did_open));
            self.p.log_once(7, &format!("opening: symbol {took_long}; app painted from {:.2} s on", self.now - did_open));
        }
    }

    fn draw(&mut self) {
        self.display.update(&self.p, self.now);
        self.advance_splash();
        let screen = self.menu.screen();
        if screen.is_none() && !self.is_placing() {
            return;
        }
        let (w, h) = self.screen_size;
        if self.repaint && self.display.is_free() {
            self.repaint = false;
            let scene = match (&self.gang, screen) {
                (Some(g), Some(_)) if self.splash.is_some() => Scene::Splash(Box::new(g.clone())),
                (Some(g), Some(_)) => Scene::Menu { menu: self.menu.clone(), gang: Box::new(g.clone()), balances: self.balances },
                _ => Scene::Move,
            };
            self.display.ask(scene, self.hints, Viewport { w, h });
        }
        let on_phone = self.on_phone();
        if on_phone && self.glass.is_waiting() {
            return;
        }
        let before = self.p.sprites.get();
        // Order 5 stays above everything of the game; 4 is the default, and the only one that reaches the screen of an
        // object. The phone layers come in fractions of the glass; the others, in screen pixels.
        if let Some(screen) = self.glass.panel().filter(|_| on_phone) {
            if !self.display.covers_the_glass() {
                return;
            }
            self.p.draw_order(4);
            self.p.draw_on_screen(screen);
            self.display.show(&self.p, [0.0, 0.0, 1.0, 1.0]);
            self.p.draw_on_screen(0);
        } else {
            self.p.draw_order(5);
            self.display.show(&self.p, if on_phone { self.p.phone_glass() } else { [0.0, 0.0, 1.0 / w, 1.0 / h] });
            self.p.draw_order(4);
        }
        if on_phone {
            self.glass.did_draw(&self.p, self.now, self.p.sprites.get() - before);
        }
    }

    fn report(&mut self) {
        if self.now < self.report_due {
            return;
        }
        self.report_due = self.now + 60.0;
        let (total, peak, n) = std::mem::take(&mut self.cost);
        let v = &mut self.display;
        self.p.log_line(&format!(
            "cost: average {:.3} ms, peak {peak:.2} ms in {n} frames; {} sprites; {} paintings, the worst {:.1} ms outside the game; {} images delivered, the worst {:.2} ms; {} props, {} people, {} vehicles, {} icons",
            total / n.max(1) as f64, self.p.sprites.take(), v.paintings, v.worst_painting, v.deliveries, v.worst_delivery, self.props.ready(), self.cast.here().len(),
            self.cars.here(), self.marks.how_many()
        ));
        (v.paintings, v.deliveries, v.worst_painting, v.worst_delivery) = (0, 0, 0.0, 0.0);
    }

    /// Which vehicles this version of the game does not have: they leave the shop. One per turn.
    pub(crate) fn check_rides(&mut self) {
        let i = self.rides_seen;
        if i < RIDES.len() {
            self.rides_seen += 1;
            self.menu.lacks[i] = !self.p.model_exists(crate::bridge::mm3_64(RIDES[i].model));
            if self.menu.lacks[i] {
                self.p.log_line(&format!("this game does not have the {}: out of the shop", RIDES[i].name));
            }
        }
    }

    /// The attack going on, if it already arrived.
    pub(crate) fn attack_here(&self) -> Option<Attack> {
        self.gang.as_ref()?.attack.filter(|a| a.here && (a.place as usize) < PLACES.len())
    }

    /// The mod is leaving and lets go of everything it held. Outside the tick VISE no longer lets us call the game:
    /// only its own functions work.
    pub fn shut_down(&mut self, in_tick: bool) {
        if let Some(mut a) = self.lowering.take() {
            a.release(&self.p);
        }
        if in_tick {
            self.closeup.end(&self.p, None);
            self.prompts.remove_all(&self.p);
            self.focus.hide(&self.p);
            self.lines.hide(&self.p);
            self.stop_the_way();
            self.display.free_pictures(&self.p);
            self.marks.remove_every(&self.p);
            self.official.show_every(&self.p);
            self.bare.leave(&self.p);
            self.lights.leave(&self.p);
            self.glass.release(&self.p);
            self.crew.leave(self.now);
            self.cast.erase_all(&self.p, self.now);
            self.wardrobe.close(&self.p);
            self.props.erase_all(&self.p);
            // At most one thing in the hands of each one.
            (0..crate::crew::SHOWN).for_each(|_| self.crew.sweep(&self.p, f64::MAX));
        }
        self.drop_phone();
        self.locks.release(&self.p);
        self.talk.close(&self.p, in_tick);
        self.placards.close(&self.p);
        self.display.close();
        self.p.log_line("left");
    }
}
