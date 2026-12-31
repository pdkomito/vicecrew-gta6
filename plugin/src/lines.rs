//! What can be done with the door or the light switch the player is at, in the game's own list at the bottom right: opening it takes a tap, and
//! what changes it for good is held, with the ring of the game around the key.

use crate::bridge::Bridge;
use std::collections::HashMap;

/// `INPUT_CONTEXT_Y`, `INPUT_CONTEXT_X` and `INPUT_INTERACT_OPTION2`: E, R and the arrow down on the keyboard; Y, X and down on
/// a pad. They are actions of the game, so the keys are the player's own.
const TAPPED: u32 = 0xD51B_784F;
const HELD: u32 = 0xE3BF_959B;
const HELD_LAST: u32 = 0x8454_3902;
/// What else is on the last one, and rests while its line shows: DROP_WEAPON, SELECT_RADAR_MODE and REVEAL_HUD.
const SHARED: [u32; 3] = [0x7DBC_D016, 0x0F39_B3D4, 0xCF8A_4ECA];
/// How long the ring takes to close, in milliseconds. If the game does not say that it did, the mod counts this much more.
const RING: i32 = 800;
const LATE: f64 = 0.35;
/// Seconds the game has to take new lines in, and until trying again when it refuses one.
const SETTLES: f64 = 1.0;
const RETRY: f64 = 1.0;
/// Frames the game has to let go of the old ones.
const TRIES: u32 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Open(u8),
    KeepOpen(u8),
    KeepClosed(u8),
    TakeOff(u8),
    /// The switch of the lights of this place.
    Lights(u8),
}

impl Line {
    fn action(self) -> u32 {
        match self {
            Line::Open(_) | Line::Lights(_) => TAPPED,
            Line::KeepOpen(_) | Line::KeepClosed(_) => HELD,
            Line::TakeOff(_) => HELD_LAST,
        }
    }
    fn is_held(self) -> bool {
        self.action() != TAPPED
    }
}

struct Shown {
    line: Line,
    text: &'static str,
    prompt: i32,
    /// Since when its key is down.
    down: Option<f64>,
}

#[derive(Default)]
pub struct Lines {
    shown: Vec<Shown>,
    made: f64,
    leaving: Vec<(i32, u32)>,
    texts: HashMap<&'static str, u32>,
    /// One of them was just chosen: nothing shows until the player lets go of the keys.
    waits: bool,
    retry_at: f64,
}

impl Lines {
    /// Every frame, with what can be done now, from the top down. What the player has just chosen.
    pub fn tend(&mut self, p: &Bridge, now: f64, wanted: &[(Line, &'static str)]) -> Option<Line> {
        self.leaving.retain_mut(|(n, tries)| {
            *tries += 1;
            !p.option_remove(*n) && *tries < TRIES
        });
        // As long as the key of the last one is down, or its line takes to leave: let go of late, it would throw the gun away.
        if self.waits || !self.leaving.is_empty() || self.shown.iter().any(|s| s.line.action() == HELD_LAST) {
            SHARED.iter().for_each(|a| p.disable_control(*a));
        }
        if self.waits {
            self.waits = [TAPPED, HELD, HELD_LAST].iter().any(|a| p.is_held(*a));
            if self.waits {
                self.hide(p);
                return None;
            }
        }
        let same = self.shown.len() == wanted.len() && self.shown.iter().zip(wanted).all(|(s, w)| (s.line, s.text) == *w);
        if !same {
            self.hide(p);
            if wanted.is_empty() || now < self.retry_at {
                return None;
            }
            self.show(p, now, wanted);
            SHARED.iter().for_each(|a| p.disable_control(*a));
        } else if now - self.made > SETTLES && !self.shown.iter().all(|s| p.option_exists(s.prompt)) {
            p.log_once(0x9A3, "the game took the lines of a door away: the mod makes them again");
            self.hide(p);
            return None;
        }
        let mut chosen = None;
        for s in &mut self.shown {
            if !s.line.is_held() {
                if p.option_pressed(s.prompt) {
                    chosen = chosen.or(Some(s.line));
                }
                continue;
            }
            if !p.is_held(s.line.action()) {
                s.down = None;
                continue;
            }
            let since = *s.down.get_or_insert(now);
            let by_the_game = p.option_filled(s.prompt);
            if by_the_game || now - since >= RING as f64 / 1000.0 + LATE {
                p.log_once(0x9A4 + by_the_game as u64, &format!("a line of a door was held; the ring of the game said so: {by_the_game}"));
                chosen = chosen.or(Some(s.line));
            }
        }
        if chosen.is_some() {
            self.hide(p);
            self.waits = true;
        }
        chosen
    }

    fn show(&mut self, p: &Bridge, now: f64, wanted: &[(Line, &'static str)]) {
        for (line, text) in wanted {
            let key = match self.texts.get(text) {
                Some(k) => Some(*k),
                None => p.text_key(text).inspect(|k| _ = self.texts.insert(text, *k)),
            };
            let Some(prompt) = key.and_then(|k| p.option_new(line.action(), k, line.is_held().then_some(RING))) else {
                p.log_once(0x9A2, "the game did not make the lines of a door");
                self.hide(p);
                self.retry_at = now + RETRY;
                return;
            };
            self.shown.push(Shown { line: *line, text, prompt, down: None });
        }
        self.made = now;
        p.log_once(0x9A6, &format!("first lines of a door: {}", wanted.iter().map(|w| w.1).collect::<Vec<_>>().join(", ")));
    }
    pub fn hide(&mut self, p: &Bridge) {
        self.leaving.extend(self.shown.drain(..).filter(|s| !p.option_remove(s.prompt)).map(|s| (s.prompt, 0)));
    }
    /// The game loaded another save, some frames ago: the ones made since then are in it, and would stay on the screen.
    pub fn forget(&mut self, p: &Bridge) {
        self.hide(p);
        self.waits = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::joaat;

    #[test]
    fn the_actions_have_the_names_of_the_game() {
        let of = |name: &str| joaat(&format!("INPUT_{name}"));
        assert_eq!([TAPPED, HELD, HELD_LAST], ["CONTEXT_Y", "CONTEXT_X", "INTERACT_OPTION2"].map(of));
        assert_eq!(SHARED, ["DROP_WEAPON", "SELECT_RADAR_MODE", "REVEAL_HUD"].map(of));
    }
}
