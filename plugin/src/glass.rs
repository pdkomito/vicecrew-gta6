//! The app inside the phone: a screen of the mod, put on the device in the place of the game's screen.
//!
//! The phone glass shows a texture the game repaints every frame: whatever a mod puts in it vanishes. So the mod asks
//! the game for a screen of its own, draws there and attaches it to the device; on closing, it attaches the game's one
//! back. The game itself shows it, on the object: it tilts, leaves the screen and gets the light along with it. The
//! path is the one of other mods that already work in the game (phone-kit, VIPhoneApp). The object is asked for at
//! every use: using the handle of one that is gone would crash the game. Once kept, it is only compared.

use crate::prompts::distance;
use crate::bridge::{Id, Bridge, V3};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    /// On the phone glass.
    #[default]
    Glass,
    /// At a fixed place on the screen.
    Screen,
}

/// The mod's screen, in pixels. It must have a different size from the game's, which is 512 x 512; this is the one
/// other mods already use.
const SIDES: [i32; 2] = [690, 1206];
/// Frames drawn on a new screen before it goes to the device: until then it shows what was in memory.
const WARM_UP: u32 = 3;
/// The game paints a few frames behind the mod: the screen is only released this long after leaving the device.
const QUIET: f64 = 0.5;
/// With the phone already put away, how long to wait for it to come back to give it its screen.
const GIVES_UP: f64 = 4.0;
/// The phone takes a few frames to reach the hand. Without it after this, the drawing goes to a fixed place on the
/// screen.
const PATIENCE: f64 = 1.5;

/// Where the game says which object is the phone, in the order of asking.
const LOOKUPS: [&str; 4] = ["current action", "main hand", "right hand", "left hand"];

/// A game texture only the mod draws in.
struct Panel {
    id: i32,
    /// The model of the phone, which the game no longer says once it is put away.
    model: u64,
    /// Frames drawn since it was made or left the device.
    draws: u32,
    /// The phone that shows it and the screen it had.
    placed: Option<(Id, i32)>,
    /// Since when nobody uses it, and since when it is off the device.
    stopped: Option<f64>,
    outside: Option<f64>,
}

struct Opened {
    pos: V3,
    model: u64,
    route: Route,
    opened_at: f64,
    /// The phone in hand in this frame, and when it was last seen.
    phone: Option<Id>,
    in_hand_at: f64,
    found: bool,
    /// The last path written to the log.
    drawn: Option<Route>,
    frames: u32,
    placed: u32,
}

#[derive(Default)]
pub struct Glass {
    /// What to try: it changes when the player switches with the key, or if the game does not give the screen.
    preferred: Route,
    opened: Option<Opened>,
    panel: Option<Panel>,
}

/// The phone in the player's hand, and by which of the questions.
fn look_up(p: &Bridge, model: u64) -> Option<(Id, usize)> {
    let who = p.player_ped().filter(|_| model != 0)?;
    (0..LOOKUPS.len()).find_map(|i| p.with_the_player(who, i).filter(|h| p.model_of(*h) == model).map(|h| (h, i)))
}

/// The player has the phone in hand.
pub fn in_hand(p: &Bridge, who: Id) -> bool {
    look_up(p, p.phone_model(who)).is_some()
}

impl Panel {
    /// The device shows the game's screen again. False while it is not known where it is.
    fn give_back(&mut self, p: &Bridge) -> bool {
        let Some((owner, game_target)) = self.placed else { return true };
        let Some((h, _)) = look_up(p, self.model) else { return false };
        // Another phone in hand: the one that showed the mod's screen no longer exists.
        if h == owner {
            p.attach_screen(h, game_target);
        }
        true
    }
}

impl Opened {
    /// What each question gave, for the log.
    fn lookup_report(&self, p: &Bridge) -> String {
        let each = |i: usize| match p.player_ped().and_then(|who| p.with_the_player(who, i)) {
            None => format!("{}: nothing", LOOKUPS[i]),
            Some(h) => {
                let meters_away = p.pos(h).map_or(-1.0, |o| distance(o, self.pos));
                format!("{}: model {:016X} at {meters_away:.2} m", LOOKUPS[i], p.model_of(h))
            }
        };
        (0..LOOKUPS.len()).map(each).collect::<Vec<_>>().join("; ")
    }

    fn no_phone(&mut self, p: &Bridge, now: f64) {
        let elapsed_since = now - self.in_hand_at;
        if self.route == Route::Screen {
            return;
        }
        if elapsed_since >= PATIENCE {
            self.route = Route::Screen;
            p.log_line(&format!("glass: phone not found (model {:016X}) in {elapsed_since:.1} s; drawing at a fixed place on the screen; {}", self.model, self.lookup_report(p)));
        } else if elapsed_since > 0.0 && p.first_time(0x511) {
            p.log_line(&format!("glass: no phone yet (model {:016X}); waiting for it; {}", self.model, self.lookup_report(p)));
        }
    }
}

impl Glass {
    /// The app opened.
    pub fn open(&mut self, p: &Bridge, now: f64, who: Id, pos: V3) {
        self.close(p);
        self.opened = Some(Opened {
            pos,
            model: p.phone_model(who),
            route: self.preferred,
            opened_at: now,
            phone: None,
            in_hand_at: now,
            found: false,
            drawn: None,
            frames: 0,
            placed: 0,
        });
    }

    /// Every frame with the app open: finds the phone and, with it in hand, asks the game for the mod's screen.
    pub fn tend(&mut self, p: &Bridge, now: f64, who: Id, pos: V3) {
        let Some(a) = &mut self.opened else { return };
        a.pos = pos;
        if self.preferred == Route::Screen {
            return;
        }
        if a.model == 0 {
            a.model = p.phone_model(who);
        }
        let found = look_up(p, a.model);
        a.phone = found.map(|(h, _)| h);
        let Some((_, i)) = found else { return a.no_phone(p, now) };
        (a.in_hand_at, a.route) = (now, Route::Glass);
        if !std::mem::replace(&mut a.found, true) {
            p.log_line(&format!("glass: phone found by the {}, {:.2} s after opening; model {:016X}", LOOKUPS[i], now - a.opened_at, a.model));
        }
        if self.panel.is_none() {
            match p.create_screen(SIDES) {
                Some(id) => self.panel = Some(Panel { id, model: a.model, draws: 0, placed: None, stopped: None, outside: None }),
                None => self.give_up(p, "the game did not give the mod a screen"),
            }
        }
    }

    /// Every frame, with the app open or not: the screen nobody uses leaves the device and, later, the game.
    pub fn update(&mut self, p: &Bridge, now: f64) {
        let uses = self.route() == Some(Route::Glass);
        let Some(k) = &mut self.panel else { return };
        if uses {
            (k.stopped, k.outside) = (None, None);
            return;
        }
        let since = *k.stopped.get_or_insert(now);
        if k.placed.is_some() {
            if !k.give_back(p) && (p.phone_open() || now - since < GIVES_UP) {
                return;
            }
            (k.placed, k.draws) = (None, 0);
        }
        if now - *k.outside.get_or_insert(now) >= QUIET {
            p.destroy_screen(k.id);
            self.panel = None;
        }
    }

    fn give_up(&mut self, p: &Bridge, why: &str) {
        p.log_line(&format!("glass: {why}; drawing at a fixed place on the screen"));
        self.preferred = Route::Screen;
        if let Some(a) = &mut self.opened {
            a.route = Route::Screen;
        }
    }

    /// The player asked for the other path. It holds until the game closes.
    pub fn switch_to(&mut self, p: &Bridge, now: f64) {
        let Some(a) = &mut self.opened else { return };
        self.preferred = if a.route == Route::Glass { Route::Screen } else { Route::Glass };
        (a.route, a.in_hand_at) = (self.preferred, now);
        p.log_line(&format!("glass: path switched by the key to {:?}", self.preferred));
    }

    pub fn route(&self) -> Option<Route> {
        self.opened.as_ref().map(|a| a.route)
    }

    /// The screen to draw the app on; empty is the whole game's.
    pub fn panel(&self) -> Option<i32> {
        self.panel.as_ref().filter(|_| self.route() == Some(Route::Glass)).map(|k| k.id)
    }

    /// Nothing is drawn now: the phone has not reached the hand yet.
    pub fn is_waiting(&self) -> bool {
        self.route() == Some(Route::Glass) && self.panel.is_none()
    }

    /// What is drawn is seen by the player.
    pub fn in_sight(&self) -> bool {
        self.route() != Some(Route::Glass) || self.panel.as_ref().is_some_and(|k| k.placed.is_some())
    }

    /// What was drawn in this frame. A warmed-up screen goes to the device, also when the phone changes.
    pub fn did_draw(&mut self, p: &Bridge, now: f64, images: u32) {
        let Some(a) = &mut self.opened else { return };
        if images == 0 {
            return;
        }
        if a.route == Route::Screen {
            if a.drawn.replace(a.route) != Some(a.route) {
                p.log_line(&format!("glass: path Screen, fixed place, {images} images in the frame"));
            }
            return;
        }
        let Some(k) = &mut self.panel else { return };
        (k.draws, a.frames) = (k.draws + 1, a.frames + 1);
        let Some(h) = a.phone.filter(|h| k.draws > WARM_UP && k.placed.is_none_or(|(owner, _)| owner != *h)) else { return };
        let game_target = p.object_screen(h);
        if game_target <= 0 || game_target == k.id {
            let why = format!("the mod's screen is {} and the phone's is {game_target}: cannot swap", k.id);
            // If the number is the same, the screen is the phone's: releasing it would blank it.
            self.panel.take_if(|k| k.id == game_target);
            return self.give_up(p, &why);
        }
        p.attach_screen(h, k.id);
        (k.placed, k.model, a.drawn) = (Some((h, game_target)), a.model, Some(Route::Glass));
        a.placed += 1;
        p.log_line(&format!("glass: path Glass, screen {} of the mod on the phone in place of {game_target}, {:.2} s after opening, {images} images in the frame", k.id, now - a.opened_at));
    }

    pub fn close(&mut self, p: &Bridge) {
        let Some(a) = self.opened.take() else { return };
        if a.frames > 0 {
            p.log_line(&format!("glass: {} frames drawn on the mod's screen, put on the phone {} times", a.frames, a.placed));
        }
    }

    /// The mod is leaving in the middle of a frame: the device goes back to the game now. The screen is left
    /// unreleased, since the game may still paint it.
    pub fn release(&mut self, p: &Bridge) {
        if let Some(mut k) = self.panel.take() {
            k.give_back(p);
        }
    }
}
