//! What the player can ask of someone by facing them, with the button to aim held: the options of the gang come up with
//! the ones the game has for anyone on the street. The keys are the ones the game keeps for more options of that kind,
//! so they are the player's own.

use crate::bridge::{Bridge, Id, V3};
use crate::prompts::distance;
use std::collections::HashMap;

/// Meters from which someone can be faced.
pub const REACH: f32 = 9.0;
/// `INPUT_INTERACT_LOCKON` and `INPUT_AIM`: one of them is held.
const HELD: [u32; 2] = [0xF898_2F00, 0xF84F_A74F];
/// `INPUT_INTERACT_OPTION1` and `INPUT_INTERACT_OPTION2`, in the order they show: up and down on the pad.
const OPTIONS: [u32; 2] = [0x760A_9C6F, 0x8454_3902];
/// What else is on the same keys, and rests while the options show: DROP_WEAPON, TOGGLE_WEAPON_SCOPE, WEAPON_SPECIAL, PHONE,
/// SELECT_RADAR_MODE and REVEAL_HUD. The first would throw the gun of the player on the ground.
const SHARED: [u32; 6] = [0x7DBC_D016, 0x3076_E97C, 0x7339_01F3, 0x4CF8_71D0, 0x0F39_B3D4, 0xCF8A_4ECA];
/// Seconds between looks at who is faced, and the ones the options stay when the player loses them for a moment.
const LOOK: f64 = 0.1;
const LINGERS: f64 = 0.35;
/// Seconds the other actions of the same keys still rest after that: the key can still be down.
const RESTS: f64 = 0.6;
/// Seconds the game has to take new options in, and frames it has to let go of the old ones.
const SETTLES: f64 = 1.0;
const TRIES: u32 = 600;
/// The texts the game has above the options, for who it does not know by name: the ones of a stranger, and the ones the
/// people of `LOOKS` bring with them, which are "Guard", "La Polilla Negra" and "Cash City Gang".
const STRANGER: [u32; 8] = [0x3F88_CBCE, 0xB849_CC12, 0x5524_A1B5, 0x24E4_B541, 0x9B16_BF27, 0x467D_545E, 0x8653_AB9D, 0x632B_814F];
/// Lines about it in the log of one session.
const LINES: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Hire(u8),
    /// Comes along or stays: see `crew::key_of`.
    Follow(u16),
    Talk(u16),
}

/// Someone who can be faced, and what can be asked of them.
pub struct Someone {
    pub h: Id,
    pub pos: V3,
    pub name: String,
    pub options: Vec<(Choice, String)>,
}

struct Shown {
    h: Id,
    options: Vec<(Choice, String)>,
    prompts: Vec<i32>,
    seen: f64,
    made: f64,
}

#[derive(Default)]
pub struct Focus {
    shown: Option<Shown>,
    /// The ones the game has not taken away yet, and how many times each was tried.
    leaving: Vec<(i32, u32)>,
    look_at: f64,
    rests_until: f64,
    texts: HashMap<String, u32>,
    /// The name that is in the place of the one of a stranger.
    called: Option<String>,
    lines: u32,
}

/// How it was found out who the player faces, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Interaction = 1,
    Target,
    Aim,
    Screen,
}

impl Focus {
    pub fn is_showing(&self) -> bool {
        self.shown.is_some()
    }
    fn say(&mut self, p: &Bridge, text: &str) {
        self.lines += 1;
        if self.lines <= LINES {
            p.log_line(text);
        }
    }

    /// Every frame in which nobody can be asked for anything.
    pub fn rest(&mut self, p: &Bridge, now: f64) {
        self.tend(p, now, [0.0; 3], &[]);
    }
    /// Every frame, with whoever is close enough. What the player has just asked for.
    pub fn tend(&mut self, p: &Bridge, now: f64, player: V3, near: &[Someone]) -> Option<Choice> {
        self.leaving.retain_mut(|(n, tries)| {
            *tries += 1;
            !p.option_remove(*n) && *tries < TRIES
        });
        if near.is_empty() || !HELD.iter().any(|a| p.is_held(*a)) {
            self.hide(p);
            self.look_at = 0.0;
        } else if now >= self.look_at {
            self.look_at = now + LOOK;
            self.look(p, now, player, near);
        }
        if self.shown.is_some() {
            self.rests_until = now + RESTS;
        }
        if now < self.rests_until {
            SHARED.iter().for_each(|a| p.disable_control(*a));
        }
        let shown = self.shown.as_ref()?;
        let i = shown.prompts.iter().position(|n| p.option_pressed(*n))?;
        let (choice, text) = shown.options[i].clone();
        self.say(p, &format!("option {text:?} chosen: {choice:?}"));
        // The answer changes what can be asked: they come up again with the new words.
        self.take_away(p);
        self.look_at = now + 0.4;
        Some(choice)
    }

    fn look(&mut self, p: &Bridge, now: f64, player: V3, near: &[Someone]) {
        let Some((x, by)) = faced(p, player, near) else {
            if self.shown.as_ref().is_some_and(|s| now - s.seen > LINGERS) {
                self.hide(p);
            }
            return;
        };
        if let Some(s) = self.shown.as_mut().filter(|s| s.h == x.h && s.options == x.options) {
            s.seen = now;
            if now - s.made < SETTLES || s.prompts.iter().all(|n| p.option_exists(*n)) {
                return;
            }
            p.log_once(0x9A1, "the game took the options of the gang away: the mod makes them again");
        }
        self.take_away(p);
        self.call(p, Some(&x.name));
        let mut prompts = Vec::new();
        for ((_, text), action) in x.options.iter().zip(OPTIONS) {
            let key = match self.texts.get(text) {
                Some(k) => *k,
                None => {
                    let Some(k) = p.text_key(text) else { break };
                    self.texts.insert(text.clone(), k);
                    k
                }
            };
            match p.option_new(action, key, None) {
                Some(n) => prompts.push(n),
                None => break,
            }
        }
        if prompts.len() < x.options.len() {
            self.leaving.extend(prompts.iter().map(|n| (*n, 0)));
            p.log_once(0x9A0, "the game did not make the options of the gang for who is faced");
            self.look_at = now + 1.0;
            return;
        }
        let texts: Vec<&str> = x.options.iter().map(|o| o.1.as_str()).collect();
        self.say(p, &format!("options for who is faced, found by {by:?} at {:.1} m: {}", distance(player, x.pos), texts.join(", ")));
        self.shown = Some(Shown { h: x.h, options: x.options.clone(), prompts, seen: now, made: now });
    }

    /// Who is of the gang, or wants to be, is not a stranger: the game shows this name with its options.
    fn call(&mut self, p: &Bridge, name: Option<&str>) {
        if self.called.as_deref() == name {
            return;
        }
        for k in STRANGER {
            match name {
                Some(n) => _ = p.override_text(k, n),
                None => p.restore_text(k),
            }
        }
        self.called = name.map(Into::into);
    }

    pub fn hide(&mut self, p: &Bridge) {
        self.take_away(p);
        self.call(p, None);
    }
    fn take_away(&mut self, p: &Bridge) {
        if let Some(s) = self.shown.take() {
            self.leaving.extend(s.prompts.iter().filter(|n| !p.option_remove(**n)).map(|n| (*n, 0)));
        }
    }
    /// The game loaded another save, some frames ago: the ones made since then are in it, and would stay on the screen.
    pub fn forget(&mut self, p: &Bridge) {
        self.take_away(p);
    }
}

/// Who the player faces: the game knows, in more than one way. When it does not say, the one closest to the middle of
/// the screen; and nobody, when it says it is someone else.
fn faced<'a>(p: &Bridge, player: V3, near: &'a [Someone]) -> Option<(&'a Someone, By)> {
    for (by, h) in [(By::Interaction, p.faced_person()), (By::Target, p.target_person()), (By::Aim, p.aimed_at())] {
        if let Some(h) = h {
            return near.iter().find(|x| x.h == h).map(|x| (x, by));
        }
    }
    /// Half the width and the height of the window around the middle, in parts of the screen.
    const WINDOW: [f32; 2] = [0.14, 0.38];
    let off = |x: &Someone| {
        let [u, v] = p.on_screen([x.pos[0], x.pos[1], x.pos[2] + 0.3])?;
        let (u, v) = ((u - 0.5).abs(), (v - 0.5).abs());
        (u < WINDOW[0] && v < WINDOW[1]).then_some(u + v * 0.3 + distance(player, x.pos) * 0.004)
    };
    near.iter().filter_map(|x| Some((off(x)?, x))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, x)| (x, By::Screen))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::joaat;

    #[test]
    fn the_actions_have_the_names_of_the_game() {
        let of = |name: &str| joaat(&format!("INPUT_{name}"));
        assert_eq!(HELD, ["INTERACT_LOCKON", "AIM"].map(of));
        assert_eq!(OPTIONS, ["INTERACT_OPTION1", "INTERACT_OPTION2"].map(of));
        assert_eq!(SHARED, ["DROP_WEAPON", "TOGGLE_WEAPON_SCOPE", "WEAPON_SPECIAL", "PHONE", "SELECT_RADAR_MODE", "REVEAL_HUD"].map(of));
    }
}
