//! Everyone keeps their own face and clothes. The game draws them each time it makes someone of the same model: here the
//! ones they came with the first time are remembered in the gang, and put back on whoever comes later.

use crate::bridge::{Bridge, Id};
use crate::cast::{Cast, Who};

/// Seconds the game has to say what someone just made is wearing, and to load the clothes of another outfit.
const TELLS: f64 = 6.0;
const LOADS: f64 = 15.0;
const EACH: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// Just arrived: what are they wearing?
    Looking { until: f64 },
    Loading { clothes: Id, until: f64 },
    /// Wearing them. The game keeps the clothes loaded only while the mod holds them.
    Worn { clothes: Id },
}

impl Stage {
    fn clothes(self) -> Option<Id> {
        match self {
            Stage::Looking { .. } => None,
            Stage::Loading { clothes, .. } | Stage::Worn { clothes } => Some(clothes),
        }
    }
}

struct Fitting {
    h: Id,
    model: u64,
    /// The outfit they had before; zero when nobody knows it yet.
    outfit: u32,
    stage: Stage,
}

#[derive(Default)]
pub struct Wardrobe {
    list: Vec<Fitting>,
    /// Clothes nobody wears anymore.
    leaving: Vec<Id>,
    look_at: f64,
}

impl Wardrobe {
    /// Someone has just come to the game.
    pub fn arrived(&mut self, now: f64, h: Id, model: u64, outfit: u32) {
        self.list.retain(|x| x.h != h);
        self.list.push(Fitting { h, model, outfit, stage: Stage::Looking { until: now + TELLS } });
    }
    /// Another save: nobody of before is in the game, and what was held went with them.
    pub fn forget(&mut self) {
        self.list.clear();
        self.leaving.clear();
    }
    /// Lets go of the clothes of everyone.
    pub fn close(&mut self, p: &Bridge) {
        let held = self.list.drain(..).filter_map(|x| x.stage.clothes());
        held.chain(self.leaving.drain(..)).for_each(|c| p.drop_clothes(c));
    }

    /// Every frame. Who was seen for the first time, and the outfit they came with. `same_save` in the frames in which the
    /// mod has just looked at the save: with another one everything went away, and there is nothing to let go of.
    pub fn tend(&mut self, p: &Bridge, now: f64, cast: &Cast, same_save: bool) -> Vec<(Who, u32)> {
        let mut learned = Vec::new();
        if same_save {
            self.leaving.drain(..).for_each(|c| p.drop_clothes(c));
        }
        if self.list.is_empty() || now < self.look_at {
            return learned;
        }
        self.look_at = now + EACH;
        let leaving = &mut self.leaving;
        self.list.retain_mut(|x| {
            if !p.exists(x.h) {
                leaving.extend(x.stage.clothes());
                return false;
            }
            match x.stage {
                Stage::Looking { until } => {
                    let wears = p.outfit_of(x.h);
                    if wears == 0 && now < until {
                        return true;
                    }
                    let who = cast.here().iter().find(|a| a.h == x.h).map(|a| a.who);
                    let says = format!("{who:?} came with outfit {wears:08X}, look {:08X}", p.look_of(x.h));
                    if x.outfit == 0 || x.outfit == wears {
                        p.log_line(&format!("{says}{}", if x.outfit == 0 { ": remembered" } else { ", the same as before" }));
                        if x.outfit == 0 && wears != 0 {
                            learned.extend(who.map(|w| (w, wears)));
                        }
                        return false;
                    }
                    let clothes = p.ask_clothes(x.model, x.outfit);
                    p.log_line(&format!("{says}; has {:08X}: the game takes the change: {}", x.outfit, clothes.is_some()));
                    let Some(clothes) = clothes else { return false };
                    x.stage = Stage::Loading { clothes, until: now + LOADS };
                    true
                }
                Stage::Loading { clothes, until } => {
                    if p.are_clothes_ready(clothes) {
                        let on = p.wear(x.h, clothes);
                        p.log_line(&format!("outfit {:08X} back on: {on}; wears {:08X}, look {:08X}", x.outfit, p.outfit_of(x.h), p.look_of(x.h)));
                        x.stage = Stage::Worn { clothes };
                        return true;
                    }
                    if now > until {
                        p.log_line(&format!("outfit {:08X} did not load in {LOADS} s", x.outfit));
                        leaving.push(clothes);
                    }
                    now <= until
                }
                Stage::Worn { .. } => true,
            }
        });
        learned
    }
}
