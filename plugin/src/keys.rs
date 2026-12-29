//! The keys the player saved in the game, and the button presses of a menu.
//!
//! The game keeps a table of actions; the one of each menu action is right below. Everything is read only.

use crate::controls::PHONE;
use crate::thread::Worker;
use crate::typing::is_text;
use crate::bridge::{Outside, Bridge, PadState};
use vicecrew_core::figures::{has_key, Hint};
use vicecrew_core::painting::Hints;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Key {
    Accept,
    Back,
    Alt,
    Extra,
    TabLeft,
    TabRight,
    Up,
    Down,
    Left,
    Right,
}
pub const COUNT: usize = 10;

struct Action {
    name: &'static str,
    /// The game actions that do the same.
    actions: &'static [u32],
    default_key: u8,
    /// The pad button in XInput and its drawings: Xbox and PlayStation.
    button: u16,
    hints: [Hint; 2],
    /// The same button for the game, whatever the pad: in its menus, in its scripts and in its front end. Which of them
    /// answers depends on what the game has open.
    by_game: [u32; 3],
}

const fn action(name: &'static str, actions: &'static [u32], default_key: u8, button: u16, hints: [Hint; 2], by_game: [u32; 3]) -> Action {
    Action { name, actions, default_key, button, hints, by_game }
}
const fn on_pads(xbox: &'static str, playstation: &'static str) -> [Hint; 2] {
    [Hint::Pad(xbox), Hint::Pad(playstation)]
}

const ACTIONS: [Action; COUNT] = [
    action("accept", &[0x43DB_F61F], 0x0D, 0x1000, on_pads("A", "cross"), [0x43DB_F61F, 0x3793_3367, 0xC7B5_340A]),
    action("back", &[0x3085_88E6], 0x08, 0x2000, on_pads("B", "circle"), [0x3085_88E6, 0x22A3_B800, 0x156F_7119]),
    action("alt", &[0xFBD7_B3E6], 0x20, 0x4000, on_pads("X", "square"), [0xFBD7_B3E6, 0xA4DB_0458, 0x6DB8_C62F]),
    action("extra", &[0xD596_CFB0], 0x46, 0x8000, on_pads("Y", "triangle"), [0xD596_CFB0, 0x771D_6E13, 0x7C01_62C0]),
    action("previous tab", &[0xCBD5_B26E], 0x51, 0x0100, on_pads("LB", "L1"), [0xCBD5_B26E, 0xE624_C062, 0xE885_EF16]),
    action("next tab", &[0x110A_D1D2], 0x45, 0x0200, on_pads("RB", "R1"), [0x110A_D1D2, 0x91E9_231C, 0x17BE_C168]),
    // The arrows of the keyboard have the same drawing as the D-pad.
    action("up", &[0x911C_B09E, 0x9CA9_7399], 0x26, 0x0001, [Hint::Key(0x26); 2], [0x911C_B09E, 0x0DC1_5ADD, 0x6319_DB71]),
    action("down", &[0x4403_F97F, 0x6389_8D36], 0x28, 0x0002, [Hint::Key(0x28); 2], [0x4403_F97F, 0xB1DA_5574, 0x05CA_7C52]),
    action("left", &[0xAD7F_CC5B], 0x25, 0x0004, [Hint::Key(0x25); 2], [0xAD7F_CC5B, 0x1AF8_1D9E, 0xA65E_BAB4]),
    action("right", &[0x65F9_EC5B], 0x27, 0x0008, [Hint::Key(0x27); 2], [0x65F9_EC5B, 0x82A9_B758, 0xDEB3_4313]),
];

/// Keyboard and pad may tell about the same press a little apart: for this long, the first one to speak is the one in use.
const ECHO: f64 = 0.3;
/// The phone hears a press a few frames after the mod.
const PHONE_ECHO: f64 = 0.5;

/// Keys that are no button of the menu, but that a program such as Steam presses for the pad: Esc and the pad's own.
fn is_from_pad(key: u8) -> bool {
    matches!(key, 0x07 | 0x1B | 0xC3..=0xDA)
}

/// The kind of pad, for the drawings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pad {
    Xbox,
    PlayStation,
}

/// One action of the game for each button of a menu.
pub fn menu_actions() -> impl Iterator<Item = u32> {
    ACTIONS.iter().map(|a| a.actions[0])
}

const THIS_VERSION_ONLY: (u64, &[u8]) = (0x0677_FB61, b"OceanWaveSim");
const TABLE: u64 = 0x0AB7_7B90;

/// The keys of the menu actions and the one of the phone.
type Saved = ([Vec<u8>; COUNT], Vec<u8>);

struct Reader(Outside);

impl Reader {
    fn read_from<const N: usize>(&self, pos: u64) -> Option<[u8; N]> {
        let mut d = [0; N];
        (self.0.memory)(pos, &mut d).then_some(d)
    }
    fn u32(&self, pos: u64) -> Option<u32> {
        self.read_from(pos).map(u32::from_le_bytes)
    }
    fn u64(&self, pos: u64) -> Option<u64> {
        self.read_from(pos).map(u64::from_le_bytes)
    }

    /// The number of an action. The table has groups of 16, with one flag byte per place; 0x80 is an empty place.
    fn number(&self, action: u32, groups: u64, how_many: u32) -> Option<u16> {
        let mut group = action / 128 % how_many;
        for _ in 0..how_many {
            let d: [u8; 0x90] = self.read_from(groups + group as u64 * 0x90)?;
            for i in 0..16 {
                let o = 0x10 + 8 * i;
                if d[i] as u32 == action % 128 && d[o..o + 4] == action.to_le_bytes() {
                    return Some(u16::from_le_bytes([d[o + 4], d[o + 5]]));
                }
            }
            if d[..16].contains(&0x80) {
                return None;
            }
            group = (group + 1) % how_many;
        }
        None
    }

    /// Up to 0xFE it is the Windows number, for the mouse too; from there on it is a pad button. F13 to F24 is
    /// TrueKeys pressing in the place of another. A use that is on wins over one that is off.
    fn of_action(&self, action: u64) -> Option<u8> {
        let mut spare = None;
        for i in 0..self.u32(action + 4)?.min(16) as u64 {
            let usage = self.u64(self.u64(action + 8)? + 8 * i)?;
            let cluster = self.u64(usage + 0x10)?;
            for j in 0..self.u32(cluster + 4)?.min(8) as u64 {
                let t = self.u32(self.u64(cluster + 8)? + 12 * j)?;
                if (1..=0xFE).contains(&t) && !(0x7C..=0x87).contains(&t) {
                    if self.read_from::<1>(usage + 0x41)?[0] != 0 {
                        return Some(t as u8);
                    }
                    spare = spare.or(Some(t as u8));
                }
            }
        }
        spare
    }

    /// The keys of the menu actions and the one of the phone.
    fn saved_keys(&self, base: u64) -> Option<Saved> {
        let badge: [u8; 12] = self.read_from(base + THIS_VERSION_ONLY.0)?;
        if badge != THIS_VERSION_ONLY.1 {
            return None;
        }
        let table = base + TABLE;
        let how_many = self.u32(table + 0x30).filter(|n| (1..=1024).contains(n))?;
        let (groups, actions) = (self.u64(table + 0x38)?, self.u64(table + 0x48)?);
        let of = |list: &[u32]| {
            list.iter().filter_map(|a| self.of_action(actions + self.number(*a, groups, how_many)? as u64 * 0x160)).collect()
        };
        Some((std::array::from_fn(|i| of(ACTIONS[i].actions)), of(&[PHONE])))
    }
}

pub struct Keys {
    /// The key that opens the phone; empty while it is not known.
    phone: Vec<u8>,
    shows: [u8; COUNT],
    bound: [Vec<u8>; COUNT],
    read_at: f64,
    /// Who reads the memory of the game and looks for a pad, away from the frame: the first took 54 ms once. Without it, the
    /// frame does it.
    pub worker: Option<Worker>,
    saved: Option<Receiver<Option<Saved>>>,
    found_pad: Option<Receiver<bool>>,
    /// The pad in hand; empty for someone on the keyboard.
    pub pad: Option<Pad>,
    /// When the keyboard spoke last, and when a button of the pad did.
    key_at: f64,
    button_at: f64,
    /// XInput knows the pad. Without that, only the game does: a DualSense, for instance.
    has_xinput: bool,
    /// The buttons the game has already shown up since the menu opened. Before that they do not count: one the game never
    /// lets go of would hold the menu.
    has_risen: [bool; COUNT],
    /// When each button was last down, by the keyboard or by the pad.
    seen_at: [f64; COUNT],
    /// Since when it is pressed and when it repeats.
    pressed: [Option<(f64, f64)>; COUNT],
    /// Waits for everything to be released before it counts: the press that opened the menu is not the menu's.
    release: bool,
    next_pad: f64,
    /// The page of the name is open, and whether the player is typing: the text keys stop being buttons.
    pub typing: Option<bool>,
}

impl Default for Keys {
    fn default() -> Self {
        Keys {
            phone: Vec::new(),
            shows: std::array::from_fn(|i| ACTIONS[i].default_key),
            bound: std::array::from_fn(|i| vec![ACTIONS[i].default_key]),
            read_at: f64::NEG_INFINITY,
            worker: None,
            saved: None,
            found_pad: None,
            pad: None,
            key_at: f64::NEG_INFINITY,
            button_at: f64::NEG_INFINITY,
            has_xinput: false,
            has_risen: [false; COUNT],
            seen_at: [f64::NEG_INFINITY; COUNT],
            pressed: [None; COUNT],
            release: true,
            next_pad: 0.0,
            typing: None,
        }
    }
}

impl Keys {
    /// Reads the saved keys; the player may have changed one, so it is done again at every open menu.
    pub fn verify(&mut self, p: &Bridge, now: f64) {
        if now - self.read_at < 30.0 {
            return;
        }
        self.read_at = now;
        let (reader, base) = (Reader(p.outside), p.game_base());
        self.saved = self.apart(move || reader.saved_keys(base));
        if self.saved.is_none() {
            self.take(p, Reader(p.outside).saved_keys(base));
        }
    }

    /// Asks the worker. Empty without one.
    fn apart<T: Send + 'static>(&self, question: impl FnOnce() -> T + Send + 'static) -> Option<Receiver<T>> {
        let (outbox, inbox) = channel();
        // Nobody may be listening anymore.
        let job = move || drop(outbox.send(question()));
        self.worker.as_ref()?.give(Box::new(job)).then_some(inbox)
    }

    /// Every frame: the saved keys may have arrived.
    pub fn tend(&mut self, p: &Bridge) {
        match self.saved.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => {}
            Some(answer) => {
                self.saved = None;
                self.take(p, answer.ok().flatten());
            }
        }
    }

    fn take(&mut self, p: &Bridge, saved: Option<Saved>) {
        let Some((saved_keys, phone)) = saved else {
            p.log_once(1, "could not read the player's keys: using the game's defaults");
            return;
        };
        self.phone = phone;
        let (before, bound) = (self.shows, self.bound.clone());
        let lady = |t: u8| saved_keys.iter().position(|s| s.contains(&t));
        for i in 0..COUNT {
            let default_key = ACTIONS[i].default_key;
            self.bound[i] = saved_keys[i].clone();
            // The default one works too, unless the player uses it for something else in the menu.
            if lady(default_key).is_none_or(|d| d == i) && !self.bound[i].contains(&default_key) {
                self.bound[i].push(default_key);
            }
            self.shows[i] = saved_keys[i].iter().copied().find(|t| has_key(*t)).unwrap_or(default_key);
        }
        if self.bound != bound {
            // One of them may be down since before the menu knew it.
            self.restart();
        }
        if self.shows != before || p.first_time(2) {
            let t: Vec<String> = (0..COUNT).map(|i| format!("{}={:02X}", ACTIONS[i].name, self.shows[i])).collect();
            p.log_line(&format!("player's keys: {} phone={:02X?}", t.join(" "), self.phone));
        }
    }

    pub fn hints(&self) -> Hints {
        let d = |t: Key| self.pad.map_or(Hint::Key(self.shows[t as usize]), |pad| ACTIONS[t as usize].hints[pad as usize]);
        Hints {
            accept: d(Key::Accept),
            back: d(Key::Back),
            tab_left: d(Key::TabLeft),
            tab_right: d(Key::TabRight),
            turn_left: d(Key::Alt),
            turn_right: d(Key::Extra),
            up: d(Key::Up),
            down: d(Key::Down),
            left: d(Key::Left),
            right: d(Key::Right),
        }
    }

    /// The key the player saved, or the default one.
    pub fn of_player(&self, t: Key) -> u8 {
        self.shows[t as usize]
    }

    /// Pressed in this frame, and not the repeat of someone holding it.
    pub fn just_pressed(&self, t: Key, now: f64) -> bool {
        self.pressed[t as usize].is_some_and(|(since, _)| since == now)
    }

    /// A menu has just opened.
    pub fn restart(&mut self) {
        self.release = true;
        self.pressed = [None; COUNT];
        self.has_risen = [false; COUNT];
    }

    /// Is any menu key still pressed?
    pub fn any_down(&self) -> bool {
        self.release || self.pressed.iter().any(Option::is_some)
    }

    /// The button that opens the phone is down now. In XInput it is the D-pad only: the stick makes the player walk.
    pub fn phone_down(&mut self, p: &Bridge, now: f64) -> bool {
        const D_PAD_UP: u16 = 0x0001;
        let front = (p.outside.in_front)();
        let (buttons, _) = self.pad_buttons(p, now, front);
        front && (self.phone.iter().any(|t| (p.outside.key)(*t)) || p.is_held(PHONE)) || buttons & D_PAD_UP != 0
    }

    /// The keys and buttons that are down now. In a frame, it comes before the mod disables the game's actions.
    pub fn down(&mut self, p: &Bridge, now: f64) -> [bool; COUNT] {
        let front = (p.outside.in_front)();
        let (buttons, sticks) = self.pad_buttons(p, now, front);
        let by_xinput = buttons | sticks;
        let by_game = self.game_buttons(p, now, front);
        let button = |t: u8| self.typing.is_none_or(|is_typing| !is_text(t, is_typing));
        let is_quiet = now - self.button_at > ECHO;
        let by_key: [bool; COUNT] = std::array::from_fn(|i| front && is_quiet && self.bound[i].iter().any(|t| button(*t) && (p.outside.key)(*t)));
        // While a pad of XInput is pressing, the game only repeats it, or takes the key of such a program for another button.
        let by_pad: [bool; COUNT] = std::array::from_fn(|i| by_game[i] && is_quiet || by_xinput & ACTIONS[i].button != 0);
        for i in (0..COUNT).filter(|i| by_pad[*i]) {
            let in_xinput = by_xinput & ACTIONS[i].button != 0;
            // The mouse wheel may also reach the game as the D-pad, without any key: that alone is not a pad in hand.
            if in_xinput || i < Key::Up as usize {
                self.pad = Some(if self.has_xinput { Pad::Xbox } else { Pad::PlayStation });
            }
            let who = match (in_xinput, by_game[i]) {
                (true, true) => "XInput and the game",
                (true, false) => "XInput",
                _ => "the game",
            };
            p.log_once(20 + i as u64, &format!("pad: \"{}\" heard from {who}", ACTIONS[i].name));
        }
        std::array::from_fn(|i| by_key[i] || by_pad[i])
    }

    /// Asking for a pad that does not exist is slow: the worker looks for it, and the frame only reads the one that answers.
    fn may_have_pad(&mut self, p: &Bridge, now: f64) -> bool {
        if self.has_xinput || self.worker.is_none() {
            return true;
        }
        match self.found_pad.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) => false,
            Some(answer) => {
                self.found_pad = None;
                self.next_pad = now + 2.0;
                answer == Ok(true)
            }
            None => {
                let ask = p.outside.pad;
                self.found_pad = self.apart(move || ask().is_some());
                false
            }
        }
    }

    /// What XInput says of the pad: the buttons that are down, and the ones the left stick stands for. It also tells who
    /// is in use, the keyboard or the pad.
    fn pad_buttons(&mut self, p: &Bridge, now: f64, front: bool) -> (u16, u16) {
        const OF_MENU: u16 = 0xF30F;
        const FAR: i16 = 19_000;
        let mut pad = PadState::default();
        if front && now >= self.next_pad && self.may_have_pad(p, now) {
            let answer = (p.outside.pad)();
            self.has_xinput = answer.is_some();
            match answer {
                Some(e) => pad = e,
                // Asking for a pad that does not exist is slow.
                None => self.next_pad = now + 2.0,
            }
        }
        // A program that presses keys for the pad does it along with the button: LB would also be Left Ctrl, which is Back.
        if pad.real && pad.buttons & OF_MENU != 0 {
            (self.button_at, self.key_at) = (now, f64::NEG_INFINITY);
        }
        if front && now - self.button_at > ECHO && (1..=0xFEu8).any(|t| !is_from_pad(t) && (p.outside.key)(t)) {
            self.key_at = now;
            self.pad = None;
        }
        if self.is_on_keyboard(now) {
            return (0, 0);
        }
        let [x, y] = pad.stick;
        let sticks = [(y > FAR, 1), (y < -FAR, 2), (x < -FAR, 4), (x > FAR, 8)].iter().filter(|s| s.0).map(|s| s.1).sum();
        (pad.buttons, sticks)
    }

    /// The game gets the keyboard as if it were a pad, with other meanings: what the pad says only counts without any key
    /// together, or right before.
    fn is_on_keyboard(&self, now: f64) -> bool {
        now - self.key_at <= ECHO
    }

    /// What the game says of the pad, whatever it is.
    fn game_buttons(&mut self, p: &Bridge, now: f64, front: bool) -> [bool; COUNT] {
        let counts = front && !self.is_on_keyboard(now);
        std::array::from_fn(|i| {
            let is_down = ACTIONS[i].by_game.iter().any(|a| p.is_held(*a));
            self.has_risen[i] |= !is_down;
            is_down && counts && self.has_risen[i]
        })
    }

    /// The phone itself heard this button. True when neither the keyboard nor the pad told the mod about it: a pad that not
    /// even the game's actions show. While someone types, the phone's Back may be a letter or Backspace; and while a pad of
    /// XInput presses, it may be the key a program presses along with another button.
    pub fn missed(&mut self, t: Key, now: f64) -> bool {
        let missed = now - self.seen_at[t as usize].max(self.button_at) > PHONE_ECHO && (self.typing.is_none() || now - self.key_at > PHONE_ECHO);
        if missed {
            self.seen_at[t as usize] = now;
        }
        missed
    }

    /// The presses of this frame, with repeat for whoever holds a key.
    pub fn update(&mut self, p: &Bridge, now: f64) -> [bool; COUNT] {
        let mut output = [false; COUNT];
        let pressed_now = self.down(p, now);
        for i in (0..COUNT).filter(|i| pressed_now[*i]) {
            self.seen_at[i] = now;
        }
        if self.release {
            self.release = pressed_now.contains(&true);
            return output;
        }
        for i in 0..COUNT {
            self.pressed[i] = match (pressed_now[i], self.pressed[i]) {
                (false, _) => None,
                (true, None) => {
                    output[i] = true;
                    Some((now, now + 0.38))
                }
                (true, Some((since, next_at))) if now >= next_at && i != Key::Accept as usize && i != Key::Back as usize => {
                    output[i] = true;
                    Some((since, now + if now - since > 1.6 { 0.045 } else { 0.085 }))
                }
                (true, same) => same,
            };
        }
        output
    }
}
