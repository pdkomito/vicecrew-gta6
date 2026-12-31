//! The game functions about people, vehicles, fights, routes and the phone's messages. All of them were tried inside
//! the game (docs/provas.md) or come from Vice Wars (MIT), which uses them on the same version: see licenses/.

use crate::bridge::{a, id, joaat, screen, v3, Aligned16, Bridge, ContactMore, Id, V3};
use std::ffi::{c_void, CString};

const NOBODY: Id = [0, 0];

/// What to look for around a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Person = 1,
    Vehicle = 2,
    Thing = 3,
}

/// The two ways of setting the destination of the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DestinationBy {
    Icon(i32),
    Point,
}

/// A place that can be robbed, while the game has it loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    pub id: u32,
    pub kind: u32,
    /// 1 quiet, 2 being robbed, 3 the robber left, 4 with the police outside.
    pub state: u32,
}
#[repr(C, align(16))]
struct SiteRecord([u32; 512]);

/// How someone fights: numbers of combat attributes to turn on and off.
pub struct Fighter {
    pub ability: i32,
    pub range: i32,
    pub on: &'static [i32],
    pub off: &'static [i32],
}

/// Who is of the player's gang fights as the partner of the story does, which comes with `take_after`. These numbers are only
/// what sets them apart: they never run, and never arrest, execute or go looking for anyone. Cover, distance and ducking stay
/// as they came. The other gangs get no numbers at all: each has its own way in the game.
pub const ALLY: Fighter = Fighter {
    ability: 1,
    range: 1,
    on: &[7, 42, 43, 50, 54],
    off: &[8, 13, 22, 25, 64, 78, 90, 122, 123, 124, 144, 145, 161],
};

/// Below this health someone with plenty to lose counts as down: the game often leaves the dead with a little.
const DOWN: i32 = 20;

fn yes(c: Option<[u64; 4]>) -> bool {
    c.is_some_and(|c| c[0] as u32 & 0xFF != 0)
}

impl Bridge {
    // Anything ---------------------------------------------------------------------------------------------------------

    pub fn exists(&self, h: Id) -> bool {
        yes(self.invoke(0xD1F0_E988_2BD4_2914, a().id(h)))
    }
    pub fn is_dead(&self, h: Id) -> bool {
        yes(self.invoke(0x18AF_B445_82A4_E077, a().id(h)))
    }
    pub fn health(&self, h: Id) -> i32 {
        self.invoke(0x158C_3F08_7DC9_7878, a().id(h)).map_or(0, |c| c[0] as i32)
    }
    pub fn max_health(&self, h: Id) -> i32 {
        self.invoke(0x92E8_F3C3_EA28_A89F, a().id(h).b(false)).map_or(0, |c| c[0] as i32)
    }
    /// The dead stay dead.
    pub fn set_health(&self, h: Id, health: i32) {
        if !self.is_dead(h) {
            self.invoke(0x7420_54EA_53D8_9812, a().id(h).i32(health).id(NOBODY).b(false).b(false));
        }
    }
    /// The most health someone can have, and all of it now. Never for the player: theirs is of the game, which keeps it.
    pub fn set_whole_health(&self, h: Id, health: i32) {
        if !self.is_dead(h) {
            self.invoke(0x7A68_274A_E991_8309, a().id(h).i32(health));
        }
        self.set_health(h, health);
    }
    /// Dead, or as good as: only for someone that `exists`.
    pub fn is_down(&self, h: Id) -> bool {
        self.is_dead(h) || self.health(h) <= DOWN && self.max_health(h) > 3 * DOWN
    }
    /// Which of the ones the player can be: 0 when the game does not say.
    pub fn character(&self) -> u32 {
        self.invoke(0x6BB6_83FC_651C_CE47, a().i32(0)).map_or(0, |c| c[0] as u32)
    }
    /// A shot of the stun gun that does no harm by itself, from nobody: the shot of a person of the mod is never fired.
    pub fn stun(&self, from: V3, to: V3) {
        const COIL_SHOCKER: u32 = 0xF591_E1D5;
        self.invoke(0x389F_90D3_7989_AB34, a().v3(from).v3(to).i32(0).b(true).u32(COIL_SHOCKER).id(NOBODY).b(true).f(-1.0).b(false));
    }
    pub fn is_stunned(&self, h: Id) -> bool {
        yes(self.invoke(0x4BEC_7117_B045_331C, a().id(h).i32(0)))
    }
    pub fn shake_the_pad(&self, ms: i32, strength: i32) {
        self.invoke(0xECA7_2F2A_B74C_7793, a().i32(0).i32(ms).i32(strength));
    }
    pub fn stop_model(&self, model: u64) {
        self.invoke(0xD742_B065_B526_9106, a().u64(model));
    }
    /// Asks for the model; true when it is in memory.
    pub fn load_model(&self, model: u64) -> bool {
        self.invoke(0x9DB9_03CF_05D7_01C5, a().u64(model));
        yes(self.invoke(0x622A_2E49_ED7C_4747, a().u64(model)))
    }
    /// Made by a script, and not by the streets.
    pub fn is_of_script(&self, h: Id) -> bool {
        yes(self.invoke(0xB24B_442E_EC7E_6F09, a().id(h)))
    }
    /// Seen by the player. Someone just made is not, until `claim`.
    pub fn is_visible(&self, h: Id) -> bool {
        yes(self.invoke(0x805B_FB35_0036_9134, a().id(h)))
    }
    pub fn is_person(&self, h: Id) -> bool {
        yes(self.invoke(0xD225_B15A_307E_896E, a().id(h)))
    }
    /// The people or vehicles of this model around the point.
    pub fn around(&self, kind: Kind, model: u64, p: V3, radius: f32) -> Vec<Id> {
        let mut v = self.everything(kind, p, radius);
        v.retain(|h| self.model_of(*h) == model);
        v
    }
    /// All of a kind around the point. The game gives 256 at most: of the things it is all of them, because a room has many.
    pub fn everything(&self, kind: Kind, p: V3, radius: f32) -> Vec<Id> {
        let item_of = match kind {
            Kind::Person => 0xBF98_232B_C004_EAAC,
            Kind::Vehicle => 0xE8C8_E64C_1A87_3751,
            Kind::Thing => 0xAFE3_1A23_E7FE_CC6D,
        };
        let Some(set) = self.invoke(0xCCDF_F9A5_5E50_E9F7, a().b(true)).map(|c| c[0] as i32) else { return Vec::new() };
        let n = self.invoke(0xF9AC_E1E1_A64A_83B4, a().v3(p).f(radius).i32(set).i32(kind as i32)).map_or(0, |c| c[0] as i32);
        let mut found = Vec::new();
        for i in 0..n.clamp(0, if matches!(kind, Kind::Thing) { 256 } else { 60 }) {
            let item = self.invoke(0xF054_89ED_D8A5_D1D3, a().i32(i).i32(set)).map(|c| c[0] as i32);
            found.extend(item.and_then(|item| self.invoke(item_of, a().i32(item))).and_then(id));
        }
        self.invoke(0xEFAB_646D_8ED4_3960, a().i32(set));
        found
    }

    // What the game has at a place -------------------------------------------------------------------------------------

    /// The things of the map of this model, inside this ball, stop being there until told otherwise. Not the ones made by
    /// scripts: the furniture of the gang has some of the same models. Asking twice for the same does nothing.
    pub fn hide_things(&self, model: u64, at: V3, radius: f32, hidden: bool) {
        let which = if hidden { 0x6555_4E82_2EC9_F6F5 } else { 0x8909_DEC5_C0C7_567A };
        self.invoke(which, a().v3(at).f(radius).u64(model).b(hidden));
    }
    pub fn is_interior_ready(&self, interior: i32) -> bool {
        interior != 0 && yes(self.invoke(0x2BA2_4037_6BEA_9F2D, a().i32(interior)))
    }
    /// A set of things of an interior, which the game turns on and off together.
    pub fn is_set_on(&self, interior: i32, set: u32) -> bool {
        yes(self.invoke(0xEDA0_A7BD_CD7E_F35D, a().i32(interior).u32(set)))
    }
    pub fn turn_set(&self, interior: i32, set: u32, on: bool) {
        match on {
            true => self.invoke(0xEE31_28C6_E8B2_F554, a().i32(interior).u32(set).i32(0).b(true)),
            false => self.invoke(0xF85A_E000_CC47_E5D3, a().i32(interior).u32(set).b(true)),
        };
    }

    // People -----------------------------------------------------------------------------------------------------------

    /// The game makes the person some frames later, and does not say which one it is.
    pub fn create_person(&self, model: u64, p: V3, heading: f32) -> bool {
        self.invoke(0x5649_5345_5045_4431, a().u64(model).v3(p).f(heading)).is_some_and(|c| c[0] as i32 == 1)
    }
    /// Someone just made comes hidden and belongs to nobody.
    pub fn claim(&self, h: Id) {
        self.invoke(0x37B2_7ED0_E86B_4B03, a().id(h).b(true));
        self.invoke(0xE261_8458_F208_96D4, a().id(h).i32(255).b(false));
        self.invoke(0xF7D1_A791_23E6_3D77, a().id(h).b(true).b(true));
        self.stay_calm(h);
        self.invoke(0xF043_FD10_68E2_C789, a().id(h).b(true));
        self.invoke(0x8371_2836_8F5D_2EEC, a().id(h).i32(0).b(false));
    }
    /// Does not run from shots nor answers to what happens around.
    pub fn stay_calm(&self, h: Id) {
        self.invoke(0x9268_240B_6075_56B2, a().id(h).b(true));
    }
    /// Answers to what happens around again.
    pub fn stay_alert(&self, h: Id) {
        self.invoke(0x9268_240B_6075_56B2, a().id(h).b(false));
    }
    pub fn side_of(&self, h: Id) -> u32 {
        self.invoke(0x9D26_A0FB_8242_2FB7, a().id(h)).map_or(0, |c| c[0] as u32)
    }
    /// On the player's side: neither shoots the other, and the police does not mind them.
    pub fn take_side(&self, h: Id, side: u32) {
        self.invoke(0x7D62_226D_37F5_8B53, a().id(h).u32(side));
        self.invoke(0xAE78_6617_524C_0DF9, a().id(h).u32(side));
        self.invoke(0x79B6_1FEA_F10E_504E, a().id(h).b(false).u32(side));
        self.invoke(0x0E8B_D0B8_7E65_22A1, a().id(h).i32(0));
    }
    fn group_of(&self, player: Id) -> Option<Id> {
        self.invoke(0x4B18_598A_0E9D_1ECC, a().id(player)).and_then(id).filter(|g| yes(self.invoke(0x060B_F441_8394_F3DD, a().id(*g))))
    }
    /// Walks with the player, in the game's own group. True when the game says they are in it.
    pub fn join_player(&self, h: Id, player: Id) -> bool {
        /// Only who is this close to the leader is let in, and stays.
        const REACH: f32 = 200.0;
        /// How the group stands around its leader and how far apart, measured in the game. Its own way is 1 m or less.
        const LOOSE: i32 = 2;
        const APART: V3 = [4.0, 3.0, 4.0];
        let group = self.group_of(player).or_else(|| {
            let new = self.invoke(0xF011_E5C2_6FC8_F141, a().i32(0)).and_then(id)?;
            self.invoke(0xAB9A_0431_D587_E69F, a().id(player).id(new).b(true));
            self.log_once(0x950, "the player had no group: the mod made one");
            Some(new)
        });
        let Some(group) = group else { return false };
        self.invoke(0x7301_1B1B_BEFD_387A, a().id(group).f(REACH));
        self.invoke(0x4E6F_915D_5756_A313, a().id(group).b(true));
        // Loose around the leader, and not all of them within a step.
        self.invoke(0x5081_73E1_31D0_A03C, a().id(group).i32(LOOSE));
        self.invoke(0xB3D7_36E9_E262_BAFF, a().id(group).f(APART[0]).f(APART[1]).f(APART[2]));
        self.invoke(0x9A24_CE4A_60CB_7F01, a().id(h).id(group));
        self.never_leaves(h, true);
        // Nor takes a vehicle of the street to keep up.
        self.invoke(0x9985_AF28_452D_5CEE, a().id(h).b(false));
        // Nobody shows up out of nowhere next to the player.
        self.invoke(0x4C0D_B9B8_D1D0_BDBF, a().id(h).id(group).b(false));
        yes(self.invoke(0xCB98_EE6E_644F_E1C7, a().id(h).id(group).b(true)))
    }
    pub fn is_with(&self, h: Id, player: Id) -> bool {
        self.group_of(player).is_some_and(|group| yes(self.invoke(0xCB98_EE6E_644F_E1C7, a().id(h).id(group).b(true))))
    }
    fn never_leaves(&self, h: Id, on: bool) {
        const NEVER_LEAVES_GROUP: i32 = 222;
        self.invoke(0x40BE_3B9C_E6EC_01B3, a().id(h).i32(NEVER_LEAVES_GROUP).b(on));
    }
    pub fn stop_following(&self, h: Id) {
        self.never_leaves(h, false);
        self.invoke(0x04EB_943D_128B_FF80, a().id(h));
    }
    /// Runs to someone, on foot and around what is in the way, and stops next to them.
    pub fn run_to(&self, h: Id, who: Id, pace: f32) {
        self.invoke(0x14F2_E77D_95F8_EDBA, a().id(h).id(who).i32(-1).f(4.0).f(pace));
    }
    /// Runs in a straight line, on foot, for who did not find a way around.
    pub fn run_straight(&self, h: Id, p: V3, pace: f32) {
        const NO_LIMIT: u64 = 0xFFFF_FFFF;
        /// Any heading at the end.
        const WHATEVER: f32 = 40_000.0;
        let block = a().id(h).v3(p).u64(NO_LIMIT << 32 | pace.to_bits() as u64).u64(0).u64(WHATEVER.to_bits() as u64);
        self.invoke(0xB0E1_9074_2894_A84B, block.u64(0).u64(0).u64(0).u64(0).u64(0));
    }
    /// Stands on their own feet, with no gesture.
    pub fn stand(&self, h: Id) {
        self.invoke(0x126C_E6A6_6E64_1EC1, a().id(h).i32(-1));
    }
    /// Leaves the game. Only for people the mod made.
    pub fn erase_person(&self, h: Id) {
        let mut h = h;
        self.invoke(0x42E6_5B68_B32C_7387, a().pointer(&mut h));
    }
    /// Someone of the game leaves it. In the same frame, or the game takes them back.
    pub fn take_out(&self, h: Id) {
        self.invoke(0xF7D1_A791_23E6_3D77, a().id(h).b(true).b(true));
        self.erase_person(h);
    }
    pub fn stop_task(&self, h: Id) {
        self.invoke(0xE950_0D32_1E10_C3ED, a().id(h).b(false).b(false));
    }
    /// In one of the game's own gestures, or still leaving it.
    pub fn in_gesture(&self, h: Id) -> bool {
        yes(self.invoke(0x7F07_AEBC_A854_B5CF, a().id(h)))
    }
    /// Leaves what they were doing. The end of a gesture has its own movement: some take a second, and some never end.
    pub fn get_up(&self, h: Id) {
        self.invoke(0xADDB_C5CF_0E3F_C5AC, a().id(h));
        self.stop_task(h);
    }
    /// For who did not leave the gesture: ends it in the middle.
    pub fn stop_now(&self, h: Id) {
        self.invoke(0x834C_DF67_555C_B075, a().id(h).b(false).b(false));
    }
    /// Walks (1) or runs (2) to the point, around what is in the way. The game calls it "by any means": far from the
    /// point they take the first vehicle they see, so it is only for short stretches.
    pub fn go_to(&self, h: Id, p: V3, pace: f32) {
        self.invoke(0x8705_C177_A43B_B734, a().id(h).v3(p).f(pace).id(NOBODY).b(false).u32(0).f(-1.0));
    }
    pub fn turn_to(&self, h: Id, heading: f32) {
        self.invoke(0x6780_E0C2_6C46_C5C8, a().id(h).f(heading).i32(2000));
    }
    /// One of the game's own gestures, until told otherwise.
    pub fn gesture(&self, h: Id, which: u32) {
        self.invoke(0xEDD6_EAB0_ADB4_ABC9, a().id(h).u32(which).i32(-1).b(true).u32(0).f(-1.0).b(false));
    }
    pub fn wander(&self, h: Id) {
        self.invoke(0xD8B0_95E4_4463_1F88, a().id(h).f(10.0).i32(10));
    }
    /// The outfit someone wears, out of the ones of their model; zero while the game does not know.
    pub fn outfit_of(&self, h: Id) -> u32 {
        self.invoke(0xC876_0534_6745_7493, a().id(h)).map_or(0, |c| c[0] as u32)
    }
    /// A number that changes with the face and the clothes.
    pub fn look_of(&self, h: Id) -> u32 {
        self.invoke(0x191D_55E2_68D6_6BAE, a().id(h)).map_or(0, |c| c[0] as u32)
    }
    /// Asks the game to load an outfit of this model. None when it refuses.
    pub fn ask_clothes(&self, model: u64, outfit: u32) -> Option<Id> {
        self.invoke(0x5649_5345_4D4F_5231, a().u64(model).u32(outfit)).and_then(id)
    }
    pub fn are_clothes_ready(&self, clothes: Id) -> bool {
        yes(self.invoke(0xFCB8_DFE9_6657_55DB, a().id(clothes)))
    }
    pub fn wear(&self, h: Id, clothes: Id) -> bool {
        yes(self.invoke(0x33E8_0177_B03D_A5B6, a().id(h).id(clothes).b(false)))
    }
    pub fn drop_clothes(&self, clothes: Id) {
        self.invoke(0x73D9_CF64_D856_1193, a().id(clothes));
    }
    pub fn in_vehicle(&self, h: Id) -> bool {
        yes(self.invoke(0xE2DA_35F4_6685_4298, a().id(h).b(false).b(false).b(false)))
    }
    pub fn vehicle_of(&self, h: Id) -> Option<Id> {
        self.invoke(0xE5D1_5782_9F6B_52FE, a().id(h).b(false)).and_then(id)
    }
    /// Where the game puts what is in the right hand. The number changes from model to model.
    pub fn hand(&self, h: Id) -> Option<i32> {
        self.invoke(0x41A5_51CE_C0BD_72F7, a().id(h).u32(joaat("PH_R_Hand"))).map(|c| c[0] as i32).filter(|n| *n >= 0)
    }
    /// Puts a thing in someone's hand. `turn` in radians.
    pub fn attach(&self, thing: Id, h: Id, bone: i32, offset: V3, turn: V3) {
        self.invoke(0x54F8_6920_9464_42C7, a().id(thing).id(h).i32(bone).v3(offset).v3(turn).b(false).b(false).b(false).b(false).i32(2));
    }
    /// A free spot of floor for people near this one: the height is the middle of the body.
    pub fn free_spot(&self, p: V3) -> Option<V3> {
        let mut out = [Aligned16([0.0; 4]), Aligned16([0.0; 4])];
        let c = self.invoke(0x75BE_6635_49E3_7178, a().v3(p).b(false).pointer(&mut out).i32(16))?;
        let q = out[0].0;
        (c[0] as u32 & 0xFF != 0 && q[..3].iter().all(|v| v.is_finite())).then_some([q[0], q[1], q[2]])
    }
    /// On the asphalt, where the cars go.
    pub fn is_on_road(&self, p: V3) -> bool {
        yes(self.invoke(0x03AC_94F6_EDA4_0B54, a().v3(p)))
    }
    /// The street closest to a place: a point of it and which way the traffic goes, in radians.
    pub fn street_near(&self, p: V3) -> Option<(V3, f32)> {
        let (mut at, mut way) = (Aligned16([0.0; 4]), Aligned16([0.0; 4]));
        let c = self.invoke(0x34DB_CCAB_DC30_02B3, a().v3(p).pointer(&mut at).pointer(&mut way).i32(1))?;
        let (q, w) = (at.0, way.0[0]);
        (c[0] as u32 & 0xFF != 0 && w.is_finite() && q[..3].iter().all(|v| v.is_finite())).then_some(([q[0], q[1], q[2]], w))
    }
    /// Something solid between two points: a wall, a vehicle or an object, other than `me`.
    pub fn is_blocked(&self, from: V3, to: V3, me: Id) -> bool {
        const SOLID: i32 = 1 | 2 | 16;
        const DONE: u32 = 2;
        let (mut hit, mut entity) = ([0i32; 4], [0u64; 2]);
        let (mut at, mut normal) = (Aligned16([0.0; 4]), Aligned16([0.0; 4]));
        let Some(c) = self.invoke(0x5CE1_AA79_C886_F927, a().v3(from).v3(to).i32(SOLID).id(me).i32(7)) else { return false };
        let c = self.invoke(0xAEF7_04E2_1217_5383, a().i32(c[0] as i32).pointer(&mut hit).pointer(&mut at).pointer(&mut normal).pointer(&mut entity).b(false));
        c.is_some_and(|c| c[0] as u32 == DONE) && hit[0] != 0
    }
    /// The player sees this ball.
    pub fn in_view(&self, p: V3, radius: f32) -> bool {
        yes(self.invoke(0x05D6_7639_D16B_E4A0, a().v3(p).f(radius)))
    }

    // Fights -----------------------------------------------------------------------------------------------------------

    /// The game copies a whole way of fighting over the one they had: cover, bursts, distance, choice of who to shoot. So it
    /// comes before anything else that is said about how they fight.
    pub fn take_after(&self, h: Id, nature: u32) {
        self.invoke(0x52D2_DBC8_4749_BCF1, a().id(h).u32(nature));
    }
    pub fn take_after_the_partner(&self, h: Id, woman: bool) {
        const JASON: u32 = 0x2B16_1C68;
        const LUCIA: u32 = 0xFF31_A8C6;
        self.take_after(h, if woman { LUCIA } else { JASON });
    }
    /// Asks for a line, by its name, in the voice the person has. False when the voice does not have it, or said it a moment ago.
    pub fn say(&self, h: Id, line: u32) -> bool {
        // Any of the ways of saying it, as the scripts of the game ask, and to nobody in particular.
        const ANY_BEAT: u64 = 0xA7D9_38A5_FFFF_FFFF;
        let mut order = [0u64, 0, line as u64, ANY_BEAT, 0x4_0000_0000, 2, 0, 0, 0x0001_0101_0000_0002, 0];
        yes(self.invoke(0xD72B_DB9D_71FB_0122, a().id(h).pointer(&mut order)))
    }
    /// Speaks with one of the voices of the game, by its whole name. What they have after it.
    pub fn give_voice(&self, h: Id, voice: u32) {
        self.invoke(0x86D4_6EAE_7127_A875, a().id(h).u32(voice));
    }
    pub fn is_talking(&self, h: Id) -> bool {
        self.invoke(0x56C9_2433_B567_1DD7, a().id(h)).is_some_and(|c| c[0] as u32 != 0)
    }
    /// Running from a fight, by the game's own decision.
    pub fn runs_away(&self, h: Id) -> bool {
        const FLEES: i32 = 207;
        yes(self.invoke(0x3855_BEAA_4F89_FCCE, a().id(h).i32(FLEES)))
    }
    pub fn train(&self, h: Id, f: &Fighter, accuracy: i32) {
        self.invoke(0xC94D_0257_389D_D3F2, a().id(h).i32(f.ability));
        self.invoke(0x6504_2FA8_B263_5EFF, a().id(h).i32(2));
        self.invoke(0x4DC1_B684_C39F_98B8, a().id(h).i32(f.range));
        self.invoke(0x67DC_25B5_F8FC_46F8, a().id(h).i32(1));
        for (list, on) in [(f.on, true), (f.off, false)] {
            for n in list {
                self.invoke(0xF86A_1FE6_6088_6B8C, a().id(h).i32(*n).b(on));
            }
        }
        self.invoke(0xE2B6_2149_8510_47A3, a().id(h).i32(accuracy));
    }
    /// Fights from cover inside this circle, and does not leave it to go after anyone.
    pub fn hold_ground(&self, h: Id, center: V3, radius: f32) {
        self.invoke(0x8C68_B7FB_62CE_AE5C, a().id(h).v3(center).f(radius).b(false).b(false).b(false));
        self.invoke(0x6504_2FA8_B263_5EFF, a().id(h).i32(1));
    }
    /// The other way around: goes after who they fight.
    pub fn leave_ground(&self, h: Id) {
        self.invoke(0xEF8B_AF56_8B2B_1FD7, a().id(h).b(false));
        self.invoke(0x6504_2FA8_B263_5EFF, a().id(h).i32(2));
    }
    /// Goes around to come from the side, as the game's own squads do, until told something else.
    pub fn go_around(&self, h: Id) {
        const ADVANCE_FLANK: u32 = 0xB00D_18DF;
        self.invoke(0x8BC5_75A3_7533_FAF9, a().id(h).u32(ADVANCE_FLANK).i32(1).f(0.0));
    }
    /// Like the friends of a mission: one bullet is not the end of them, they do not give up, what they do does not
    /// bring the police to the player, and theirs count for more. The gun stays in the gang when they fall.
    pub fn toughen(&self, h: Id) {
        const NO_INFLUENCE_ON_THE_POLICE: i32 = 7;
        const NO_CRITICAL_HITS: i32 = 209;
        const NO_SURRENDER: i32 = 801;
        for flag in [NO_INFLUENCE_ON_THE_POLICE, NO_CRITICAL_HITS, NO_SURRENDER] {
            self.invoke(0x40BE_3B9C_E6EC_01B3, a().id(h).i32(flag).b(true));
        }
        // The game takes people out of the fight, down and with 10 of health, however much they had left.
        self.invoke(0x2753_BEA2_BB08_AA07, a().id(h).b(false));
        self.invoke(0x31DD_415D_8CC3_782B, a().id(h));
        self.invoke(0xE2E6_2E57_B895_18D3, a().id(h).i32(0).b(false));
        for kind in 0..19 {
            self.invoke(0x3820_10F8_E2E7_29CB, a().id(h).i32(kind).f(1.5));
        }
    }
    pub fn fight(&self, h: Id, target: Id) {
        self.invoke(0x05CB_045D_D0DA_2651, a().id(h).id(target).b(true));
        self.invoke(0xF845_3B7B_0E99_1B7B, a().id(h).id(target).u32(0).i32(0).i32(0).i32(0));
    }
    /// Fights without leaving the seat they are in, or the way they always do.
    pub fn stay_in_the_seat(&self, h: Id, on: bool) {
        const LEAVES_VEHICLES: i32 = 75;
        self.invoke(0xF86A_1FE6_6088_6B8C, a().id(h).i32(LEAVES_VEHICLES).b(!on));
    }
    /// Who the player is aiming at.
    pub fn aimed_at(&self) -> Option<Id> {
        self.person_from(0xF47C_F152_597E_83EE, |c| c)
    }
    /// Who the player faces, for what can be done with people on the street.
    pub fn faced_person(&self) -> Option<Id> {
        self.person_from(0x3CD0_DB1E_C11E_0857, |c| c.b(false).b(false))
    }
    /// Who the player's aim is locked on.
    pub fn target_person(&self) -> Option<Id> {
        self.person_from(0x6637_598F_5199_C222, |c| c)
    }
    /// The functions that answer yes or no, and who it is in a place given to them.
    fn person_from(&self, function: u64, rest: impl Fn(crate::bridge::Args) -> crate::bridge::Args) -> Option<Id> {
        let mut out = [[0u64; 2]; 2];
        yes(self.invoke(function, rest(a().i32(0).pointer(&mut out)))).then_some(())?;
        let h = unsafe { std::ptr::read_volatile(&out[0]) };
        // It can be a car or a thing: nothing of what is asked about people works with those.
        (h != NOBODY && self.exists(h) && self.is_person(h)).then_some(h)
    }
    /// After this one. The game often says no while they shoot.
    pub fn is_fighting(&self, h: Id, target: Id) -> bool {
        self.is_shooting(h) || yes(self.invoke(0x9959_D871_B7A6_0E03, a().id(h).id(target)))
    }
    /// The police is after the player, or knows of what they did. The level alone is zero with the first stars on.
    pub fn is_wanted(&self, player: Id) -> bool {
        self.invoke(0xC608_3B9E_AAA4_6238, a().id(player).i32(0).b(true)).is_some_and(|c| c[0] as i32 >= 0)
    }
    pub fn call_off_the_police(&self, player: Id) {
        self.invoke(0x6D73_8559_B1B4_6693, a().id(player));
    }
    pub fn is_shooting(&self, h: Id) -> bool {
        yes(self.invoke(0x32F8_0E5E_CB9E_97D7, a().id(h)))
    }
    /// Gives a gun. The player only gets it if there is room, so as not to lose one; the others change theirs for it.
    pub fn give_gun(&self, h: Id, gun: u32, to_player: bool) -> bool {
        self.invoke(0x5649_5345_4749_5631, a().id(h).u32(gun).i32(1).i32(if to_player { 0 } else { 2 })).is_some_and(|c| c[0] as i32 == 1)
    }
    pub fn has_gun(&self, h: Id, gun: u32) -> bool {
        yes(self.invoke(0x770B_D743_7213_4FD0, a().id(h).u32(gun).i32(0).b(false)))
    }
    /// What this person has in hand, or picked to have; 0 is nothing.
    pub fn gun_of(&self, h: Id) -> u32 {
        self.invoke(0xA8FE_D254_7BDA_3A0F, a().id(h)).map_or(0, |c| c[0] as u32)
    }
    pub fn put_gun_away(&self, h: Id) {
        const BARE_HANDS: u32 = 0x5595_784F;
        self.hold_gun(h, BARE_HANDS);
    }
    pub fn hold_gun(&self, h: Id, gun: u32) {
        self.invoke(0xAB68_83F3_5209_6D4D, a().id(h).u32(gun).b(true).i32(0).b(false).b(false).i32(0));
    }

    // Robberies --------------------------------------------------------------------------------------------------------

    /// The places that can be robbed around the player.
    pub fn robbery_sites(&self) -> Vec<Site> {
        const MOST: i32 = 8;
        let n = self.invoke(0x5E5F_5D67_7AF5_5278, a()).map_or(0, |c| c[0] as i32);
        (0..n.clamp(0, MOST)).filter_map(|i| {
            let mut out = SiteRecord([0; 512]);
            let told = yes(self.invoke(0x2861_5A54_F669_5440, a().i32(i).pointer(&mut out)));
            let at = |byte: usize| unsafe { std::ptr::read_volatile(&out.0[byte / 4]) };
            told.then(|| Site { id: at(0x14), kind: at(0x20), state: at(0x1C) })
        }).collect()
    }
    /// With the hands up, or on the floor: they go on like this with nobody aiming at them.
    pub fn has_surrendered(&self, h: Id) -> bool {
        yes(self.invoke(0x47C1_D415_A888_64AA, a().id(h)))
    }
    /// In a fight with this one, whether they shoot or not.
    pub fn is_after(&self, h: Id, target: Id) -> bool {
        yes(self.invoke(0x9959_D871_B7A6_0E03, a().id(h).id(target)))
    }
    /// In a fight with somebody, whoever it is.
    pub fn is_in_a_fight(&self, h: Id) -> bool {
        self.is_after(h, NOBODY)
    }
    /// Fighting with the hands, or with what is not a gun.
    pub fn is_brawling(&self, h: Id) -> bool {
        yes(self.invoke(0xE152_AEA6_B1DF_64D3, a().id(h)))
    }
    /// Who has this one in their arms.
    pub fn who_holds(&self, h: Id) -> Option<Id> {
        self.invoke(0x9DD6_2CE8_2F48_514A, a().id(h)).and_then(id)
    }
    /// Has a gun, a blade or anything else in hand.
    pub fn is_armed(&self, h: Id) -> bool {
        const ANYTHING: i32 = 7;
        yes(self.invoke(0xF5C1_568E_3496_F097, a().id(h).i32(ANYTHING)))
    }
    /// Wants to arrest someone and not to kill them. True since the first warning, from any distance.
    pub fn is_arresting(&self, h: Id) -> bool {
        yes(self.invoke(0x2AD2_42DA_5633_87A9, a().id(h)))
    }
    pub fn is_aiming(&self, h: Id) -> bool {
        yes(self.invoke(0x4A30_2195_3243_129D, a().id(h)))
    }
    /// Stays this far from this person, or closer, with the gun on them, and never fires: the game has them shoot when
    /// `SHOOTS` is true.
    pub fn keep_covered(&self, h: Id, who: Id, far: f32) {
        const SHOOTS: bool = false;
        const NO_LIMIT: i32 = -1;
        const GIVE_OR_TAKE: f32 = 1.0;
        self.invoke(0xEBD3_07C0_D2AC_D155, a().id(h).id(who).id(who).b(SHOOTS).i32(NO_LIMIT).f(far).f(GIVE_OR_TAKE).i32(0));
    }
    /// Walks to this point with the gun on someone, without firing. On getting there the gun goes down.
    pub fn go_covering(&self, h: Id, to: V3, who: Id) {
        const NO_SHOTS: i32 = 0;
        self.invoke(0x1526_51B8_4D5E_9BBB, a().id(h).v3(to).id(who).f(1.0).f(0.3).i32(NO_SHOTS).i32(0).u32(0).id(NOBODY));
    }
    /// This one and the other no longer bump into each other, until `bump_again`.
    pub fn let_through(&self, h: Id, other: Id) {
        const ONE_FRAME: bool = false;
        self.invoke(0x7DDC_3C72_1FC8_40F9, a().id(h).id(other).b(ONE_FRAME));
    }
    pub fn bump_again(&self, h: Id) {
        self.invoke(0xFB9C_DD30_93F6_2E7C, a().id(h));
    }
    /// Takes a thing of the game out of the world: money somebody picked up.
    pub fn pick_up(&self, thing: Id) {
        self.invoke(0xF7D1_A791_23E6_3D77, a().id(thing).b(true).b(true));
        let mut h = thing;
        self.invoke(0x42E6_5B68_B32C_7387, a().pointer(&mut h));
    }

    // Vehicles ---------------------------------------------------------------------------------------------------------

    /// The model has to be in memory. There is no way to take it out of the game later.
    pub fn create_vehicle(&self, model: u64, p: V3, heading: f32) -> bool {
        self.invoke(0x5649_5345_4352_5631, a().u64(model).v3(p).f(heading)).is_some_and(|c| c[0] as i32 == 1)
    }
    pub fn settle_vehicle(&self, h: Id) {
        self.invoke(0x37B2_7ED0_E86B_4B03, a().id(h).b(true));
        self.invoke(0xE261_8458_F208_96D4, a().id(h).i32(255).b(false));
        self.invoke(0xF7D1_A791_23E6_3D77, a().id(h).b(true).b(true));
        self.invoke(0xFE1F_80AD_8D9C_CCDA, a().id(h).b(true).i32(0).b(false));
        // It is born asleep: a motorcycle would hang in the air until somebody touched it.
        self.invoke(0x0F1D_F8CF_8EFC_EE52, a().id(h));
        self.make_legal(h);
    }
    /// Bought and paid for: the game takes what a mod makes for stolen, and the police comes after whoever drives it.
    pub fn make_legal(&self, vehicle: Id) {
        self.invoke(0x12C6_863A_44A5_C057, a().id(vehicle).b(true));
        self.invoke(0x200D_A365_93CD_037E, a().id(vehicle).b(false));
    }
    pub fn driver(&self, h: Id) -> Option<Id> {
        self.who_sits(h, -1)
    }
    /// Who is in this seat; -1 is the wheel.
    pub fn who_sits(&self, vehicle: Id, seat: i32) -> Option<Id> {
        self.invoke(0x8F49_AC99_44BF_22DD, a().id(vehicle).i32(seat)).and_then(id)
    }
    /// The seat of the vehicle this one is in.
    pub fn seat_of(&self, h: Id, vehicle: Id) -> i32 {
        (0..self.seats(vehicle).min(8)).find(|s| self.who_sits(vehicle, *s) == Some(h)).unwrap_or(-1)
    }
    fn class_of(&self, vehicle: Id) -> u32 {
        self.invoke(0xB9A1_D69F_41F0_839E, a().id(vehicle)).map_or(u32::MAX, |c| c[0] as u32)
    }
    /// Not a boat, a helicopter, a plane or a train.
    pub fn goes_by_road(&self, vehicle: Id) -> bool {
        !matches!(self.class_of(vehicle), 14..=16 | 21 | u32::MAX)
    }
    /// Parked on the street with nobody in it, in one piece and open: any of the crew can take it.
    pub fn can_be_taken(&self, vehicle: Id) -> bool {
        /// From the small ones to the fastest ones, the ones for any ground and the vans: no motorcycles, trucks or buses.
        const CARS: std::ops::RangeInclusive<u32> = 0..=7;
        const ROUGH: u32 = 9;
        const VANS: u32 = 12;
        /// The locked ones are 7: they would have to break the window.
        const OPEN: i32 = 1;
        let class = self.class_of(vehicle);
        (CARS.contains(&class) || class == ROUGH || class == VANS)
            && self.driver(vehicle).is_none() && self.who_sits(vehicle, 0).is_none() && !self.is_dead(vehicle)
            && self.invoke(0xB0DB_962C_3798_02EB, a().id(vehicle)).is_some_and(|c| c[0] as i32 <= OPEN)
            && yes(self.invoke(0xF09D_8C86_4792_D64E, a().id(vehicle).b(false).b(false)))
            // The cars of the police are the ones of everyone else with another paint: these come with the lights on.
            && !yes(self.invoke(0x2BD8_340A_7E06_12F6, a().id(vehicle)))
    }
    pub fn put_at_the_wheel(&self, h: Id, vehicle: Id) {
        self.put_in_seat(h, vehicle, -1);
    }
    /// At once. The driver is -1, and the others count from 0.
    pub fn put_in_seat(&self, h: Id, vehicle: Id, seat: i32) {
        self.invoke(0x61E3_F9C2_08A4_F29D, a().id(h).id(vehicle).i32(seat));
    }
    /// How many people go inside besides the driver. After these seats the game counts the places to hang on to the outside
    /// of the vehicle: who goes there falls at the first post on the way.
    pub fn seats(&self, vehicle: Id) -> i32 {
        const TAKEN_TOO: bool = true;
        self.invoke(0xD592_7975_08A1_08A0, a().id(vehicle).b(TAKEN_TOO)).map_or(0, |c| c[0] as i32 - 1)
    }
    pub fn is_seat_free(&self, vehicle: Id, seat: i32) -> bool {
        yes(self.invoke(0x355B_131B_1FAD_3E4E, a().id(vehicle).i32(seat)))
    }
    /// Where to stand to get in this seat, for who is on the other side of the vehicle; None for who is already on its side.
    /// From the other side the game goes for the closest door: to the seat next to the wheel, that is the one of the driver.
    pub fn other_side(&self, from: V3, vehicle: Id, seat: i32) -> Option<V3> {
        /// Meters from the middle of the vehicle: outside of the door, and enough to be on that side.
        const OUTSIDE: f32 = 1.6;
        const ENOUGH: f32 = 1.0;
        /// Boats and trains have no doors to go around to.
        const NO_DOORS: [u32; 2] = [14, 21];
        if NO_DOORS.contains(&self.class_of(vehicle)) {
            return None;
        }
        let (at, (sin, cos)) = (self.pos(vehicle)?, self.heading(vehicle)?.sin_cos());
        // The wheel and the seats behind it are on the left.
        let side = if seat % 2 == 0 { 1.0 } else { -1.0 };
        let along = if seat < 1 { 0.3 } else { -0.8 };
        let across = (from[0] - at[0]) * cos + (from[1] - at[1]) * sin;
        let right = side * OUTSIDE;
        (across * side < ENOUGH).then(|| [at[0] + cos * right - sin * along, at[1] + sin * right + cos * along, at[2]])
    }
    /// Runs to the door and gets in this seat; -1 is the wheel. The seat goes to the group of the game too when the vehicle is
    /// the one of the player, so that both want the same.
    pub fn get_in(&self, h: Id, vehicle: Id, seat: i32, of_player: bool) {
        /// As long as it takes: with 0 the game does nothing.
        const NO_HURRY: i32 = -1;
        /// Goes on with it when something gets in the way.
        const GOES_ON: i32 = 1;
        /// Without it the game pulls out whoever is on the way to the seat, even the player at the wheel.
        const PULLS_NOBODY_OUT: i32 = 1 << 23;
        if of_player {
            self.invoke(0x1394_30C3_F422_4726, a().id(h).i32(seat));
        }
        let how = if seat < 0 { GOES_ON } else { GOES_ON | PULLS_NOBODY_OUT };
        self.invoke(0xB92F_6357_3DF1_AF55, a().id(h).id(vehicle).i32(NO_HURRY).i32(seat).f(2.0).i32(how));
    }
    /// At the wheel of `vehicle`, goes after this other one, as fast as it goes and through the red lights, and stops behind it.
    pub fn drive_after(&self, h: Id, vehicle: Id, other: Id) {
        /// Measured in the game: with these it stays 10 to 40 m behind, and stops at 6 m.
        const FASTEST: f32 = 45.0;
        const IN_A_HURRY: u32 = 786_468;
        const BEHIND: i32 = 8;
        self.invoke(0xFBD0_3A3C_4E6A_0057, a().id(h).f(1.0));
        self.invoke(0xF9D9_1C49_03AB_A560, a().id(h).id(vehicle).id(other).f(FASTEST).u32(IN_A_HURRY).i32(BEHIND).b(false));
    }
    pub fn get_out(&self, h: Id, vehicle: Id) {
        self.invoke(0x5B6F_41FD_2C24_319E, a().id(h).id(vehicle).i32(0).id(NOBODY).u64(0).i32(0));
    }
    /// Out of it, or away from it when they were still on the way to the door.
    pub fn leave_vehicle(&self, h: Id, vehicle: Id) {
        if self.in_vehicle(h) {
            self.get_out(h, vehicle);
        } else {
            self.stop_now(h);
        }
    }
    /// Drives around with no destination, at this speed in meters per second.
    pub fn drive_away(&self, h: Id, vehicle: Id, speed: f32) {
        self.invoke(0x62CC_82FF_B7FE_BD6A, a().id(h).id(vehicle).f(speed).u32(786_603).b(false));
    }

    // The map and the messages of the game -----------------------------------------------------------------------------

    pub fn icon_move(&self, n: i32, p: V3) {
        self.invoke(0x1DC2_B631_B009_8B0A, a().i32(n).v3(p));
    }
    pub fn icon_scale(&self, n: i32, scale: f32) {
        self.invoke(0x84D0_5DA8_2C78_BBE9, a().i32(n).f(scale));
    }
    /// The player's own destination, as if set on the map by hand: the game draws the route and shows the distance.
    pub fn set_destination(&self, way: DestinationBy, to: V3) {
        const PLAYER: i32 = 0;
        match way {
            DestinationBy::Icon(icon) => self.invoke(0x0CC0_B6F6_B3F6_09C7, a().i32(PLAYER).i32(icon)),
            // Three loose numbers: this one does not take a point.
            DestinationBy::Point => self.invoke(0x43D5_F41A_ED04_7FF0, a().f(to[0]).f(to[1]).f(to[2]).i32(0)),
        };
    }
    /// Where the destination of the player is, whoever set it.
    pub fn destination(&self) -> Option<V3> {
        yes(self.invoke(0x3954_A11B_DFD4_E440, a())).then(|| self.invoke(0x3C08_78C4_D64C_F2F8, a()).and_then(v3))?
    }
    pub fn clear_destination(&self) {
        self.invoke(0xFDF2_CBC6_0573_BE17, a());
    }
    pub fn subtitle(&self, text: &str, ms: i32) {
        let t = CString::new(text).unwrap_or_default();
        self.invoke(0x5649_5345_5355_4231, a().pointer(t.as_ptr() as *mut i8).i32(ms));
    }
    /// The line of the objective, like in a mission. The number is to take it away.
    pub fn objective(&self, text: &str) -> Option<u32> {
        let t = CString::new(text).ok()?;
        self.invoke(0x5649_5345_4F42_4A31, a().pointer(t.as_ptr() as *mut i8).i32(0)).map(|c| c[0] as u32).filter(|n| *n != 0)
    }
    pub fn clear_objective(&self, n: u32) {
        self.invoke(0x5649_5345_4F42_4A30, a().u32(n));
    }
    /// A mission of the story is going on. False when VISE cannot tell.
    pub fn on_mission(&self) -> bool {
        let Some((ctx, f)) = self.from_table(screen::MISSION_FLAG_GET) else { return false };
        let f: extern "C" fn(*mut c_void, *mut i32) -> i32 = unsafe { std::mem::transmute(f) };
        let mut on = 0;
        f(ctx, &mut on) == 0 && on != 0
    }

    // The group on the phone -------------------------------------------------------------------------------------------

    /// Puts the gang in the phone's contacts, or changes the one already there (`who` is 0 for a new one).
    pub fn contact(&self, who: u32, name: &str, under: &str, picture: u64) -> Option<u32> {
        let (ctx, f) = self.from_table(screen::PHONE_CONTACT_ADD)?;
        let f: extern "C" fn(*mut c_void, u32, *const i8, *const ContactMore, *mut u32) -> i32 = unsafe { std::mem::transmute(f) };
        let (n, u) = (CString::new(name).ok()?, CString::new(under).ok()?);
        let more = ContactMore { size: std::mem::size_of::<ContactMore>() as u32, under: u.as_ptr(), picture, choices: std::ptr::null(), how_many: 0, rings: 0 };
        let mut out = 0;
        (self.succeeded("phone_contact_add", f(ctx, who, n.as_ptr(), &more, &mut out)) && out != 0).then_some(out)
    }
    pub fn contact_remove(&self, who: u32) {
        if let Some((ctx, f)) = self.from_table(screen::PHONE_CONTACT_REMOVE) {
            let f: extern "C" fn(*mut c_void, u32) -> i32 = unsafe { std::mem::transmute(f) };
            f(ctx, who);
        }
    }
    /// A message in the game's own conversation, received or sent. Up to 255 bytes.
    pub fn sms(&self, who: u32, text: &str, sent: bool) -> bool {
        let t = CString::new(text).unwrap_or_default();
        self.invoke(0x5649_5345_534D_5331, a().u32(who).pointer(t.as_ptr() as *mut i8).i32(sent as i32).u32(0)).is_some_and(|c| c[0] as u32 != 0)
    }
    /// The answers the player can choose from, one per line; empty takes them away.
    pub fn sms_answers(&self, who: u32, lines: &str) -> bool {
        let t = CString::new(lines).unwrap_or_default();
        self.invoke(0x5649_5345_534D_5332, a().u32(who).pointer(t.as_ptr() as *mut i8)).is_some_and(|c| c[0] as i32 > 0)
    }
    /// The answer the player chose since the last question.
    pub fn sms_chosen(&self, who: u32) -> Option<usize> {
        const TAKE: i32 = -3;
        self.invoke(0x5649_5345_534D_5333, a().u32(who).i32(TAKE)).and_then(|c| usize::try_from(c[0] as i32).ok())
    }
    /// The player opened the conversation since the last question.
    pub fn sms_opened(&self, who: u32) -> bool {
        const OPENED: i32 = -2;
        self.invoke(0x5649_5345_534D_5333, a().u32(who).i32(OPENED)).is_some_and(|c| c[0] as i32 == 1)
    }
    pub fn sms_clear(&self, who: u32) {
        self.invoke(0x5649_5345_534D_5330, a().u32(who));
    }
    /// The notice of a message that arrived, with the sound of the game's.
    pub fn sms_notice(&self, who: u32, from: &str, title: &str, body: &str, picture: u64) -> bool {
        const SMS: u32 = 1;
        let [f, t, b] = [from, title, body].map(|s| CString::new(s).unwrap_or_default());
        self.invoke(0x5649_5345_5048_4E31, a().u32(who).pointer(f.as_ptr() as *mut i8).pointer(t.as_ptr() as *mut i8).pointer(b.as_ptr() as *mut i8)
            .u32(SMS).u64(picture).u32(6000)).is_some_and(|c| c[0] as u32 != 0)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_names_of_vise_are_eight_letters() {
        let of = |s: &str| u64::from_be_bytes(s.as_bytes().try_into().unwrap());
        assert_eq!(of("VISEPED1"), 0x5649_5345_5045_4431);
        assert_eq!(of("VISECRV1"), 0x5649_5345_4352_5631);
        assert_eq!(of("VISEGIV1"), 0x5649_5345_4749_5631);
        assert_eq!(of("VISEGPS1"), 0x5649_5345_4750_5331);
        assert_eq!(of("VISEOBJ1"), 0x5649_5345_4F42_4A31);
        assert_eq!(of("VISESUB1"), 0x5649_5345_5355_4231);
        assert_eq!(of("VISEPHN1"), 0x5649_5345_5048_4E31);
        assert_eq!(of("VISEMOR1"), 0x5649_5345_4D4F_5231);
    }
}
