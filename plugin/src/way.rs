//! The route to a place of the gang: the player's own destination, as if they had set it on the map by hand. The game draws
//! the line, on foot and driving, and the player can take it away or change it like any other.

use crate::bridge::{Bridge, V3};
use crate::marks::ours;
use crate::world::DestinationBy;

/// Meters from which the player got there, and within which a destination is the one of the mod.
const HERE: f32 = 30.0;
const SAME: f32 = 60.0;
/// Seconds the icon of the place has to be on the map, and the game has to answer.
const WAITS: f64 = 2.0;
const ANSWERS: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    New,
    Asked(DestinationBy),
    Set,
    Refused,
}

pub struct Way {
    pub to: V3,
    stage: Stage,
    since: f64,
    look_at: f64,
}

fn flat(a: V3, b: V3) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Way {
    pub fn new(now: f64, to: V3) -> Self {
        Way { to, stage: Stage::New, since: now, look_at: 0.0 }
    }

    fn is_ours(&self, p: &Bridge) -> bool {
        p.destination().is_some_and(|d| flat(d, self.to) < SAME)
    }

    /// Every frame. `icon` is the one of the place, once it is on the map. False when the route is over.
    pub fn tend(&mut self, p: &Bridge, now: f64, player: V3, icon: Option<i32>) -> bool {
        let away = flat(self.to, player);
        if away < HERE {
            p.log_line(&format!("got to the place of the route, {away:.0} m from the point"));
            self.clear(p);
            return false;
        }
        if now < self.look_at {
            return true;
        }
        let ask = |by| {
            p.set_destination(by, self.to);
            Stage::Asked(by)
        };
        self.look_at = now + ANSWERS;
        self.stage = match (self.stage, icon) {
            // The game may have just removed it by itself, and the mod only finds out in a while.
            (Stage::New, Some(icon)) if ours(p, icon, self.to) => ask(DestinationBy::Icon(icon)),
            (Stage::New, _) if now - self.since < WAITS => {
                self.look_at = 0.0;
                Stage::New
            }
            (Stage::New, _) => ask(DestinationBy::Point),
            (Stage::Asked(by), _) if self.is_ours(p) => {
                p.log_line(&format!("route on the map by {by:?}, {away:.0} m away; the destination of the game is {:?}", p.destination()));
                Stage::Set
            }
            (Stage::Asked(DestinationBy::Icon(_)), _) => ask(DestinationBy::Point),
            (Stage::Asked(DestinationBy::Point), _) => {
                p.log_line(&format!("the game did not take the destination; it says {:?}", p.destination()));
                Stage::Refused
            }
            (Stage::Set, _) if !self.is_ours(p) => {
                p.log_line("the player changed the destination: the route is over");
                return false;
            }
            (stage, _) => stage,
        };
        true
    }

    /// The destination leaves the map, unless the player already chose another.
    pub fn clear(&self, p: &Bridge) {
        if self.stage != Stage::New && self.is_ours(p) {
            p.clear_destination();
        }
    }
}
