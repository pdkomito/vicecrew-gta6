//! The lights of a place of the gang: on or off, as the gang left them. The game puts out the lights of a hideout with nobody of
//! it left there: its groups of lights go to a state in which each lamp is multiplied by zero. The mod gives those groups, at
//! that place alone, the state they have when it is lit, and looks again now and then, because the game puts its own back.

use crate::bridge::{a, Bridge, V3};
use vicecrew_core::data::OURS;
use vicecrew_core::gang::Gang;
use vicecrew_core::lamps::LAMPS;
use vicecrew_core::places::PLACES;
use vicecrew_core::turf;

const EVERY: f64 = 0.5;
/// Meters from the ground of a place at which its lights are looked after.
const NEAR: f32 = 120.0;
/// Meters from a switch at which it can be used, and how far up or down from it someone may be standing.
const REACH: f32 = 1.1;
const LEVEL: f32 = 2.2;
/// What the game answers for a group that is not in its memory.
const NOT_THERE: u32 = 0x922E_DF8C;

impl Bridge {
    pub(crate) fn light_state(&self, group: u32) -> u32 {
        self.invoke(0xC15A_CC90_F5FD_6D94, a().u32(group)).map_or(NOT_THERE, |c| c[0] as u32)
    }
    fn set_light_state(&self, group: u32, state: u32) {
        self.invoke(0xD8D8_6CF6_ABAE_9BD1, a().u32(group).u32(state));
    }
    /// The group follows the hours of the game again.
    fn free_light_state(&self, group: u32) {
        self.invoke(0xC463_19F1_8F5A_A1F3, a().u32(group));
    }
}

#[derive(Default)]
pub struct Lights {
    due: f64,
    /// The place whose lights are as the gang wants them, and the groups the mod changed there.
    place: Option<u8>,
    changed: Vec<u32>,
}

impl Lights {
    /// Everything goes back to the hours of the game.
    pub fn leave(&mut self, p: &Bridge) {
        self.changed.drain(..).for_each(|g| p.free_light_state(g));
        *self = Lights::default();
    }
    /// Somebody used a switch: no need to wait for the next look.
    pub fn soon(&mut self) {
        self.due = 0.0;
    }
    pub fn tend(&mut self, p: &Bridge, now: f64, g: &Gang, pos: V3) {
        if now < self.due {
            return;
        }
        self.due = now + EVERY;
        let near = (0..PLACES.len() as u8).filter(|i| g.owners[*i as usize] == OURS && !LAMPS[*i as usize].groups.is_empty())
            .map(|i| (i, turf::of_place(i).edge(pos))).filter(|x| x.1 < NEAR).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
        if self.place != near {
            self.leave(p);
            (self.place, self.due) = (near, now + EVERY);
        }
        let Some(place) = near else { return };
        let lit = g.is_lit(place);
        for &(group, on, off) in LAMPS[place as usize].groups {
            let is = p.light_state(group);
            if is == NOT_THERE {
                continue;
            }
            let wanted = if lit { on } else { off };
            if wanted == 0 {
                // Only lit by day: the game takes care of it, unless the mod had put it out.
                if let Some(i) = self.changed.iter().position(|c| *c == group) {
                    self.changed.remove(i);
                    p.free_light_state(group);
                }
            } else if is != wanted {
                p.set_light_state(group, wanted);
                if !self.changed.contains(&group) {
                    self.changed.push(group);
                }
                let after = p.light_state(group);
                p.log_once(0x7B00_0000 | (group as u64) << 32 | (place as u64) << 1 | lit as u64,
                    &format!("lights of {}: group {group:08X} from {is:08X} to {wanted:08X}, and the game says {after:08X}", PLACES[place as usize].name));
            }
        }
    }
}

/// The switch next to someone, by the place it is of, and how far it is.
pub fn switch_near(g: &Gang, pos: V3) -> Option<(u8, f32)> {
    let place = turf::at(g, pos)? as u8;
    let lamps = &LAMPS[place as usize];
    let far = lamps.switches.iter().filter(|s| (s[2] - pos[2]).abs() < LEVEL).map(|s| (s[0] - pos[0]).hypot(s[1] - pos[1])).fold(f32::MAX, f32::min);
    (far < REACH && !lamps.groups.is_empty()).then_some((place, far))
}
