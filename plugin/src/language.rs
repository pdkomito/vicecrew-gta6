//! Follows the language the game is set to, and asks the game for the names of its own districts, places and gangs in it.

use crate::bridge::Bridge;
use vicecrew_core::data::FACTIONS;
use vicecrew_core::districts;
use vicecrew_core::lang::{detect, Lang, Locale};
use vicecrew_core::places::PLACES;
use std::collections::HashMap;
use std::sync::Arc;

/// Seconds between looks at the language: the player can change it in the middle of the game.
const EACH: f64 = 3.0;
/// After this many looks without an answer, the mod goes on in English.
const ATTEMPTS: u32 = 5;
const NAMES: usize = districts::NAMES.len() + PLACES.len() + FACTIONS.len();
/// How many of them the mod asks about in a frame.
const TOGETHER: usize = 4;

/// The English name and the key of its text in the game.
fn name(i: usize) -> (&'static str, u32) {
    let (d, p) = (districts::NAMES.len(), PLACES.len());
    match i {
        i if i < d => (districts::NAMES[i], districts::KEYS[i]),
        i if i < d + p => (PLACES[i - d].name, PLACES[i - d].key),
        i => (FACTIONS[i - d - p].name, FACTIONS[i - d - p].key),
    }
}

#[derive(Default)]
pub struct Language {
    pub locale: Arc<Locale>,
    found: Option<Lang>,
    look_at: f64,
    attempts: u32,
    /// How many names were already asked about.
    asked: usize,
    names: HashMap<&'static str, String>,
}

impl Language {
    /// Every frame. True when the texts on the screen have to change.
    pub fn tend(&mut self, p: &Bridge, now: f64) -> bool {
        if now >= self.look_at {
            self.look_at = now + EACH;
            self.attempts += 1;
            match detect(|key| p.game_text(key)) {
                Some(lang) if self.found != Some(lang) => {
                    p.log_line(&format!("language: {} (number {:08X} in the game)", lang.code(), p.language_number()));
                    self.found = Some(lang);
                    self.names.clear();
                    self.asked = if lang == Lang::English { NAMES } else { 0 };
                    self.locale = Arc::new(Locale { lang, ..Default::default() });
                    return true;
                }
                None if self.attempts == ATTEMPTS && self.found.is_none() => {
                    p.log_line(&format!("language: not recognized (number {:08X} in the game); the mod stays in English", p.language_number()));
                }
                _ => {}
            }
        }
        if self.found.is_none() || self.asked == NAMES {
            return false;
        }
        for (name, key) in (self.asked..NAMES).take(TOGETHER).map(name) {
            // A name with formatting marks is not one to show.
            if let Some(text) = p.game_text(key).filter(|t| !t.contains(['~', '<', '\n'])) {
                self.names.insert(name, text);
            }
            self.asked += 1;
        }
        if self.asked < NAMES {
            return false;
        }
        p.log_once(0x700, &format!("language: {} of {NAMES} names come from the game", self.names.len()));
        self.locale = Arc::new(Locale { lang: self.locale.lang, places: std::mem::take(&mut self.names) });
        true
    }

    /// For the test tools: this one, whatever the game is set to. The names of the places come out in English.
    #[cfg(feature = "rehearsal")]
    pub fn hold(&mut self, lang: Lang) {
        (self.look_at, self.found, self.asked) = (f64::MAX, Some(lang), NAMES);
        self.locale = Arc::new(Locale { lang, ..Default::default() });
    }

    /// The names are all here, or will not come.
    pub fn settled(&self) -> bool {
        if self.found.is_some() { self.asked == NAMES } else { self.attempts >= ATTEMPTS }
    }
}
