//! The game's own interaction prompts. They vanish when a menu is open and when a game loads: that is why they are
//! made again.

use crate::bridge::{Bridge, V3};
use vicecrew_core::gang::Thing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A piece of furniture of the headquarters.
    Piece(Thing),
    /// A keypad for the door next to the player.
    Fit,
}

pub struct Wanted {
    pub target: Target,
    pub pos: V3,
    pub text: String,
}

struct Placed {
    target: Target,
    pos: V3,
    text: String,
    id: i32,
    before: bool,
}

#[derive(Default)]
pub struct Prompts {
    placed: Vec<Placed>,
    verify: f64,
    pending: f64,
}

pub fn distance(a: V3, b: V3) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl Prompts {
    pub fn sync(&mut self, p: &Bridge, now: f64, wanted: Vec<Wanted>) {
        self.placed.retain(|b| {
            let stays = wanted.iter().any(|d| d.target == b.target && d.text == b.text && distance(d.pos, b.pos) < 0.02);
            if !stays {
                p.prompt_remove(b.id);
            }
            stays
        });
        if now >= self.verify {
            self.verify = now + 1.0;
            self.placed.retain(|b| p.prompt_exists(b.id));
        }
        for d in wanted {
            if now < self.pending || self.placed.iter().any(|b| b.target == d.target) {
                continue;
            }
            match p.prompt_new(d.pos, &d.text) {
                Some(id) => {
                    p.log_once(0x100, &format!("prompt {:?} placed at {:.2}, {:.2}, {:.2}", d.target, d.pos[0], d.pos[1], d.pos[2]));
                    self.placed.push(Placed { target: d.target, pos: d.pos, text: d.text, id, before: false });
                }
                None => self.pending = now + 1.0,
            }
        }
    }

    /// The one that was just pressed.
    pub fn pressed(&mut self, p: &Bridge) -> Option<Target> {
        let mut which = None;
        for b in &mut self.placed {
            let now = p.prompt_pressed(b.id);
            if now && !b.before {
                which = which.or(Some(b.target));
            }
            b.before = now;
        }
        which
    }

    pub fn remove_all(&mut self, p: &Bridge) {
        for b in self.placed.drain(..) {
            p.prompt_remove(b.id);
        }
    }

    /// The game loaded another save: the old numbers are no longer ours.
    pub fn forget(&mut self) {
        self.placed.clear();
    }
}
