//! The camera of the mod, right in front of a keypad. The game goes back to its own as soon as nobody asks for this one.

use crate::bridge::{a, joaat, Bridge, Id};
use crate::doors::Pad;
use vicecrew_core::keypad::CAMERA;

#[derive(Default)]
pub struct Closeup {
    camera: Option<i32>,
    /// Whose body was taken out of the way.
    hidden: Option<Id>,
}

impl Bridge {
    fn camera_new(&self, pad: &Pad) -> Option<i32> {
        let (away, opening, _) = CAMERA;
        // From in front of the keypad, looking back at it.
        let turn = [0.0, 0.0, pad.out[0].atan2(-pad.out[1])];
        self.invoke(0xD81D_29F4_6746_6460, a().u32(joaat("DEFAULT_SCRIPTED_CAMERA")).v3(pad.front(away)).v3(turn).f(opening).b(false).i32(2)).map(|c| c[0] as i32).filter(|n| *n > 0)
    }
    fn camera_shows(&self, camera: i32, yes: bool) {
        self.invoke(0x9EC7_FF37_78D6_A435, a().i32(camera).b(yes));
        self.screen_shows_cameras(yes);
    }
    fn screen_shows_cameras(&self, yes: bool) {
        self.invoke(0x1B6B_D1B0_CCD7_EE98, a().b(yes).b(false).i32(0).b(true).b(false).i32(0));
    }
    /// The screen goes back to the camera of the game. Another save may have taken this one away already.
    fn camera_ends(&self, camera: i32) {
        if self.invoke(0x89B0_28FB_EAC5_2BA8, a().i32(camera)).is_some_and(|c| c[0] as u32 & 0xFF != 0) {
            self.camera_shows(camera, false);
            self.invoke(0x2802_AEBA_B198_1F49, a().i32(camera).b(false));
        } else {
            self.screen_shows_cameras(false);
        }
    }
    /// The body stays where it is, and is not drawn.
    fn body_shows(&self, h: Id, yes: bool) {
        if yes {
            self.invoke(0xB886_2654_8BB4_610B, a().id(h));
        } else {
            self.invoke(0xE261_8458_F208_96D4, a().id(h).i32(0).b(false));
        }
    }
}

impl Closeup {
    pub fn is_on(&self) -> bool {
        self.camera.is_some()
    }
    pub fn show(&mut self, p: &Bridge, pad: &Pad, player: Id) -> bool {
        self.end(p, Some(player));
        self.camera = p.camera_new(pad);
        if let Some(c) = self.camera {
            p.camera_shows(c, true);
            p.body_shows(player, false);
            self.hidden = Some(player);
        }
        self.is_on()
    }
    /// Every frame without the keypad. With a save on its way in the player may not be there yet: their body is seen again
    /// as soon as they are, unless it is another one.
    pub fn end(&mut self, p: &Bridge, player: Option<Id>) {
        if let Some(c) = self.camera.take() {
            p.camera_ends(c);
        }
        if let Some(h) = self.hidden {
            if p.exists(h) {
                p.body_shows(h, true);
                self.hidden = None;
            } else if player.is_some_and(|x| x != h) {
                self.hidden = None;
            }
        }
    }
}

/// While the player types, the numbers of the keyboard also draw guns and put them away: that is done outside the game, so
/// there is no action of it to disable. What they had in hand when they began goes back to it.
#[derive(Default)]
pub struct Hand {
    had: Option<u32>,
    until: f64,
    due: f64,
}

/// The last number can still change it after the page closed.
const LINGERS: f64 = 0.6;

impl Hand {
    pub fn tend(&mut self, p: &Bridge, now: f64, player: Id, types: bool) {
        if types {
            self.until = now + LINGERS;
            self.had.get_or_insert_with(|| p.gun_of(player));
        }
        let Some(had) = self.had.filter(|_| now >= self.due) else { return };
        self.due = now + 0.2;
        if p.gun_of(player) != had {
            p.log_once(0x9F0, "a number of the keyboard changed the gun in hand: it goes back");
            if had == 0 {
                p.put_gun_away(player);
            } else {
                p.hold_gun(player, had);
            }
        }
        if now >= self.until {
            self.had = None;
        }
    }
}
