//! The game's phone while the mod's app is open: the button presses it must not receive, and how to put it away.

use crate::bridge::{Bridge, HomePlace, HomeScreen, Id};
use crate::controls::PHONE;
use crate::glass::in_hand;
use crate::keys::{Key, Keys, COUNT};
use vicecrew_core::gang::Thing;
use vicecrew_core::menu::Screen;

/// What the phone's home screen (SCRN_HomeScreen) does with Accept, with Back and with the Reminders key:
/// LaunchFocusedApp, TEMP_EXIT_SCREEN and LaunchSuggestionsView.
const OPEN: usize = 0;
const BACK: usize = 1;
const REMINDERS: usize = 2;
const PRESSES: [u32; 3] = [0xE15D_E0A1, 0xDE4D_21CB, 0x42AB_4B87];
/// The game may handle the press a little after the mod sees it: the lock stays until then.
const SLACK: f64 = 0.25;

/// Without them, Accept would open another app underneath, the Reminders letter would open Reminders, and Back would
/// close the phone instead of changing the page.
#[derive(Default)]
pub struct Locks {
    held: [bool; 3],
    release_at: Option<f64>,
    /// Accept is locked because of the highlighted icon, with the app still closed.
    on_icon: bool,
    /// How many Back presses VISE took from the phone since the app opened.
    pub backs: u32,
}

impl Locks {
    pub fn hold(&mut self, p: &Bridge) {
        (self.release_at, self.on_icon) = (None, false);
        for (held, keypress) in self.held.iter_mut().zip(PRESSES) {
            *held = *held || p.phone_lock(keypress, true);
        }
    }
    pub fn held(&self) -> [bool; 3] {
        self.held
    }
    pub fn release_soon(&mut self, now: f64) {
        self.release_at = Some(now + SLACK);
    }
    /// Every frame. `pressing`: the player has not let go of the key that closed the screen.
    pub fn update(&mut self, p: &Bridge, now: f64, pressing: bool) {
        if self.release_at.is_some_and(|t| now >= t && (!pressing || now >= t + 1.0)) {
            self.release(p);
        }
    }
    /// With the app closed and its icon highlighted, Accept is already the mod's: VISE only opens the app while it
    /// knows which icon is highlighted, and the lock takes the press before it looks at that. True when the player
    /// pressed it.
    pub fn watch_icon(&mut self, p: &Bridge, is_highlighted: bool) -> bool {
        // What the app held goes first.
        if self.release_at.is_some() || self.held[OPEN] && !self.on_icon {
            return false;
        }
        if is_highlighted && !self.on_icon {
            self.held[OPEN] = p.phone_lock(PRESSES[OPEN], true);
            self.on_icon = self.held[OPEN];
            // What was counted before is not from now.
            p.held_presses(PRESSES[OPEN]);
            return false;
        }
        if !is_highlighted && std::mem::take(&mut self.on_icon) {
            self.release_one(p, OPEN);
        }
        self.on_icon && p.held_presses(PRESSES[OPEN]).is_some_and(|n| n > 0)
    }
    fn release_one(&mut self, p: &Bridge, which: usize) {
        if std::mem::take(&mut self.held[which]) {
            p.phone_lock(PRESSES[which], false);
        }
    }
    /// Back belongs to the phone again.
    pub fn release_back(&mut self, p: &Bridge) {
        self.release_one(p, BACK);
    }
    pub fn release(&mut self, p: &Bridge) {
        (self.release_at, self.on_icon) = (None, false);
        self.release_one(p, OPEN);
        self.release_one(p, BACK);
        self.release_one(p, REMINDERS);
    }
    /// The app has just opened: the presses VISE counted until now did not come from the player inside it.
    pub fn forget_presses(&mut self, p: &Bridge) {
        self.presses_held(p);
        self.backs = 0;
    }
    /// Did VISE take Accept or Back from the phone since the last question? The phone hears any pad, and also the ones the
    /// mod does not.
    pub fn presses_held(&mut self, p: &Bridge) -> [(Key, bool); 2] {
        let [accepts, backs] = [OPEN, BACK].map(|i| self.held[i].then(|| p.held_presses(PRESSES[i])).flatten().unwrap_or(0));
        self.backs += backs;
        [(Key::Accept, accepts > 0), (Key::Back, backs > 0)]
    }
}

/// The game tells that the old home screen is gone 1.4 to 2.9 s after the phone closes. From 1.0.0 to 1.1.0, if the
/// phone is already open again, VISE takes it for the new screen and forgets the phone: no app opens until it is put
/// away. This is how long the phone stays closed.
const LATE_NOTICE: f64 = 3.2;
/// During the first part of the gesture of putting the phone away, the game itself ignores its button.
const GESTURE: f64 = 0.5;

/// The phone does not open again before VISE can see it. A press during the wait opens it right after.
#[derive(Default)]
pub struct Reopening {
    was_open: bool,
    closed_at: Option<f64>,
    was_down: bool,
    wanted: bool,
    /// How many times its button was pressed for the player, and when the next one is.
    presses: u32,
    next_at: f64,
}

impl Reopening {
    /// Every frame. `is_free`: nothing of the mod is open, and it is not putting the phone away itself.
    pub fn tend(&mut self, p: &Bridge, keys: &mut Keys, now: f64, who: Id, is_open: bool, is_free: bool) {
        if std::mem::replace(&mut self.was_open, is_open) != is_open {
            *self = Reopening { was_open: is_open, closed_at: (!is_open).then_some(now), was_down: true, ..Default::default() };
            if !is_open && is_free {
                keys.verify(p, now);
            }
        }
        let Some(elapsed) = self.closed_at.map(|t| now - t) else { return };
        if !is_free {
            // The button has another use now: a press of before does not count, and one that goes on neither.
            (self.wanted, self.was_down) = (false, true);
        } else if elapsed < LATE_NOTICE {
            p.disable_control(PHONE);
            let is_down = keys.phone_down(p, now);
            self.wanted |= is_down && !self.was_down && elapsed >= GESTURE;
            (self.was_down, self.next_at) = (is_down, now + 0.1);
        } else if !self.wanted || self.presses == 3 || in_hand(p, who) {
            // In hand without the home screen: the player is in one of the game's apps.
            self.closed_at = None;
        } else if now >= self.next_at {
            p.phone_on_pad();
            (self.presses, self.next_at) = (self.presses + 1, now + 0.5);
        }
    }
}

/// Lines about the home screen in the log, in a whole session.
const LINES: u32 = 80;

/// The app's icon on the phone's home screen. VISE says which icon is highlighted, but it forgets it without the
/// highlight having moved: then the icon stays highlighted for the player and Accept does nothing. The mod remembers
/// the last answer until another icon comes, or until the player leaves the home screen.
#[derive(Default)]
pub struct HomeIcon {
    is_ours: bool,
    /// Icon, place and fillings of the last answer.
    seen: Option<(u32, i32, u64)>,
    /// Back or Reminders was pressed: the home screen may not be there anymore.
    has_left: bool,
    was_down: bool,
    lines: u32,
}

impl HomeIcon {
    pub fn is_ours(&self) -> bool {
        self.is_ours
    }

    /// Every frame with the phone open and, with it closed, only to forget. True while the icon is highlighted.
    pub fn look(&mut self, p: &Bridge, screen: Option<&HomeScreen>, app: u32) -> bool {
        let answer = screen.map(|s| (s.tile, s.slot, s.fills));
        if answer != self.seen {
            if self.lines < LINES {
                self.lines += 1;
                p.log_line(&match answer {
                    Some((tile, slot, fills)) => format!("phone: home screen {fills}, icon {tile:08X} highlighted at {slot}{}", if tile == app { ", ViceCrew" } else { "" }),
                    None => "phone: no home screen".into(),
                });
            }
            let is_same_screen = matches!((answer, self.seen), (Some(a), Some(b)) if a.2 == b.2);
            self.is_ours &= is_same_screen;
            if let Some((tile, ..)) = answer.filter(|a| a.0 != 0) {
                (self.is_ours, self.has_left) = (tile == app, false);
            }
            self.seen = answer;
        }
        self.is_ours
    }

    /// With the app closed, what the keys say: true for an Accept that will reach nobody, because VISE has forgotten
    /// the icon and with that it takes the phone's Select away.
    pub fn is_pressed(&mut self, down: [bool; COUNT]) -> bool {
        self.has_left |= down[Key::Back as usize] || down[Key::Alt as usize];
        let accept = down[Key::Accept as usize];
        let was_down = std::mem::replace(&mut self.was_down, accept);
        accept && !was_down && self.is_ours && !self.has_left && self.seen.is_some_and(|s| s.0 == 0)
    }

    /// The app opened: the keys pressed from here on are not for the home screen.
    pub fn did_open(&mut self) {
        (self.has_left, self.was_down) = (false, true);
    }
}

/// The icons of the home screen are in rows of four. Left and Right go on to the row before and after, and at the ends the
/// highlight stays.
const IN_A_ROW: i32 = 4;
const STEPS: [(Key, i32); 4] = [(Key::Left, -1), (Key::Right, 1), (Key::Up, -IN_A_ROW), (Key::Down, IN_A_ROW)];
/// An arrow held for longer may walk more than one icon.
const HOLD: f64 = 0.4;
/// VISE says where the highlight went a little after the arrow.
const ANSWER: f64 = 0.25;
/// A phone being put away is still in the hand for less than this.
const PUTTING_AWAY: f64 = 1.0;

/// VISE 1.1.0 can forget the home screen with the phone in the player's hand: about 1.2 s after some openings the game gets
/// rid of the old screen, and VISE takes that for the new one. The phone goes on as usual and the locks still work, but
/// nobody says which icon is highlighted anymore: the mod follows it by the arrows.
#[derive(Default)]
pub struct Forgotten {
    is_on: bool,
    was_open: bool,
    /// Something was pressed that can take the player out of the home screen.
    has_left: bool,
    /// Where the app is and how many icons there are, from while VISE knew. None on the pages without it.
    place: Option<(i32, i32)>,
    is_elsewhere: bool,
    slot: i32,
    /// Fillings and place of VISE's last answer, and when to ask again for a place it did not give.
    seen: (u64, i32),
    ask_at: f64,
    /// Where an arrow pressed just now takes the highlight, while VISE does not say it.
    next: Option<(i32, f64)>,
    before: [bool; COUNT],
    /// The last time each button was not down.
    up_at: [f64; COUNT],
    /// Since when, until the log says it.
    since: Option<f64>,
    is_pressed: bool,
}

impl Forgotten {
    /// VISE does not know the home screen, and the player has it in hand.
    pub fn is_on(&self) -> bool {
        self.is_on
    }
    /// The page of the home screen that shows is not the one of the app.
    pub fn is_elsewhere(&self) -> bool {
        self.is_elsewhere
    }
    pub fn on_ours(&self) -> bool {
        self.is_on && self.place.is_some_and(|(ours, _)| ours == self.slot)
    }
    /// Accept was pressed on the app's icon in this frame.
    pub fn is_pressed(&self) -> bool {
        self.is_pressed
    }

    fn step(&self, pressed: &[bool; COUNT]) -> Option<i32> {
        let (_, how_many) = self.place?;
        let to = STEPS.iter().filter(|s| pressed[s.0 as usize]).fold(self.slot, |at, s| if (0..how_many).contains(&(at + s.1)) { at + s.1 } else { at });
        (to != self.slot).then_some(to)
    }

    /// Every frame. `down`: the buttons of whoever is at the home screen, and none while something of the mod is open.
    /// `in_app`: the mod's app is the one on the phone.
    pub fn tend(&mut self, p: &Bridge, now: f64, who: Id, down: Option<[bool; COUNT]>, in_app: bool, app: u32) {
        let is_open = p.phone_open();
        let was_open = std::mem::replace(&mut self.was_open, is_open);
        let pressed: [bool; COUNT] = std::array::from_fn(|i| down.is_some_and(|d| d[i]) && !self.before[i]);
        self.before = down.unwrap_or([true; COUNT]);
        for i in (0..COUNT).filter(|i| down.is_none_or(|d| !d[*i])) {
            self.up_at[i] = now;
        }
        let press = |t: Key| pressed[t as usize];
        self.is_pressed = false;
        if is_open {
            if !was_open && !std::mem::take(&mut self.is_on) {
                // The highlight begins on the first icon, and VISE only says so when it moves.
                (self.slot, self.has_left, self.next, self.is_elsewhere) = (0, false, None, false);
            }
            if let Some(to) = self.step(&pressed) {
                self.next = Some((to, now));
            }
            if let Some(s) = p.home_screen() {
                let answer = (s.fills, s.slot);
                if self.seen != answer || self.place.is_none() && now >= self.ask_at {
                    (self.place, self.is_elsewhere) = match p.home_place(app) {
                        HomePlace::At(i, n) => (Some((i, n)), false),
                        HomePlace::Elsewhere => (None, true),
                        HomePlace::Unknown => (self.place.filter(|_| s.fills == self.seen.0), self.is_elsewhere),
                    };
                    if s.slot >= 0 {
                        (self.slot, self.has_left, self.next) = (s.slot, false, None);
                    }
                    (self.seen, self.ask_at) = (answer, now + 0.25);
                }
            }
            let on_ours = self.place.is_some_and(|(ours, _)| ours == self.slot);
            self.has_left |= press(Key::Accept) && !on_ours || press(Key::Back) || press(Key::Alt);
            return;
        }
        if was_open {
            if let Some((to, _)) = self.next.take().filter(|n| now - n.1 < ANSWER) {
                self.slot = to;
            }
            self.is_on = self.place.is_some() && (in_app || !self.has_left);
            self.since = Some(now);
        }
        self.is_on = self.is_on && in_hand(p, who);
        if !self.is_on {
            return;
        }
        if self.since.take_if(|t| now - *t >= PUTTING_AWAY).is_some() {
            p.log_line("phone: VISE lost sight of the home screen; the mod follows the highlighted icon by the arrows");
        }
        if let Some(to) = self.step(&pressed) {
            self.slot = to;
        }
        let is_held = STEPS.iter().any(|s| now - self.up_at[s.0 as usize] > HOLD);
        self.is_pressed = press(Key::Accept) && self.on_ours();
        // The phone went away, another app or the Reminders opened, or the highlight may be anywhere.
        self.is_on = !(is_held || press(Key::Back) || press(Key::Alt) || press(Key::Accept) && !self.is_pressed);
    }
}

/// The ways to put the phone away, from the one closest to what the player does to the roughest.
const PHASES: [&str; 4] = ["Back through the game's control", "the player's Back key", "phone state", "delete the phone"];
const EACH: f64 = 0.6;
/// Frames with Back pressed, and seconds with the player's key.
const FRAMES: u32 = 2;
const TAP: f64 = 0.06;

/// What waits for the phone to go away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Then {
    Full(Screen),
    /// And if what is still missing goes after it.
    Place(Thing, bool),
}

/// Puts the phone away before a rig is placed: `move_rig` disables controls and would leave it in the middle of the
/// screen.
pub struct Lowering {
    /// What opens when the phone is away.
    pub then: Then,
    /// VISE does not know the phone is open: the hand of the player says it.
    by_hand: bool,
    since: f64,
    phase: usize,
    frames: u32,
    key: Option<(u8, f64)>,
}

impl Lowering {
    pub fn new(then: Then, now: f64, by_hand: bool) -> Self {
        Lowering { then, by_hand, since: now, phase: 0, frames: 0, key: None }
    }

    /// Every frame. True when the phone went down, or when there is nothing left to try.
    pub fn update(&mut self, p: &Bridge, now: f64, who: Id, back: u8) -> bool {
        let passed = now - self.since;
        if !p.phone_open() && !(self.by_hand && in_hand(p, who)) {
            self.release(p);
            p.log_line(&format!("phone put away in {passed:.2} s, in stage {}: {}", self.phase + 1, PHASES[self.phase]));
            return true;
        }
        if self.key.is_some_and(|(_, at)| now - at >= TAP && self.frames >= FRAMES) {
            self.release(p);
        }
        if passed >= EACH * PHASES.len() as f64 {
            self.release(p);
            p.log_line(&format!("the phone did not go away in {passed:.1} s: the mod goes on with it in hand"));
            return true;
        }
        let phase = ((passed / EACH) as usize).min(PHASES.len() - 1);
        if phase != self.phase {
            (self.phase, self.frames) = (phase, 0);
        }
        self.frames += 1;
        match (phase, self.frames) {
            (0, 1..=FRAMES) => p.back_on_pad(),
            (1, 1) => {
                // With another window in front, the key would go to that one; when the player is already pressing it,
                // there is nothing to imitate.
                if (p.outside.in_front)() && !(p.outside.key)(back) {
                    (p.outside.tap)(back, true);
                    self.key = Some((back, now));
                } else {
                    p.log_line("phone: no Back key press (the game is not in front, or the key is already down)");
                }
            }
            (2, 1) => p.put_phone_away(who),
            (3, 1) => p.close_phone(who),
            _ => {}
        }
        false
    }

    /// No key is left pressed by the mod.
    pub fn release(&mut self, p: &Bridge) {
        if let Some((t, _)) = self.key.take() {
            (p.outside.tap)(t, false);
        }
    }
}
