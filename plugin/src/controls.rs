//! Game actions that stay disabled while a screen of the mod is open (the list from VISE's screen kit).

pub const PHONE: u32 = 0x4CF8_71D0;

/// INPUT_GAME_MENU_UP, DOWN, LEFT and RIGHT: with the app open on the phone, they would move the highlight of the home
/// screen underneath, and the app would close with another icon highlighted.
pub const ARROWS: [u32; 4] = [0x911C_B09E, 0x4403_F97F, 0xAD7F_CC5B, 0x65F9_EC5B];

#[rustfmt::skip]
pub const DISABLE: [u32; 40] = [
    0x4CF871D0, 0x0F39B3D4, 0x972F8D1E, 0xE8342FF2, 0x580C4473, 0xF1301666, 0xAC4BD4F1, 0xD9D0E1C0,
    0x8FFC75D6, 0xCEFD9220, 0x07CE1E61, 0xF84FA74F, 0xB2F377E8, 0xE30CD707, 0xDE794E3E, 0xDB096B85,
    0x06052D11, 0x7DCA9C75, 0xB73BCA77, 0xF19BE385, 0x9469BE68, 0xCEE12B50, 0xD0842EDF, 0xF78D7337,
    0x7F8D09B8, 0x9959A6F0, 0xF8982F00, 0xF63A17F9, 0x26A18F47, 0x09A92B8B, 0xF6BB7378, 0x424BD2D2,
    0xFEFAB9B4, 0x63A0D258, 0x65D24C98, 0x22E0F7E7, 0x9785CE13, 0x889A626F, 0x4D8FB4C1, 0xFDA83190,
];

/// What the letters of the keyboard do in the game besides the list above: with the page of the name open, P would open the
/// pause menu, M the map, and in a car W and F would drive and get out. PHONE goes off too: N would put the phone away.
/// FRONTEND_PAUSE and its alternate, MAP, PLAYER_TASKLOG, FEED_INTERACT, PING, DETONATE, REVEAL_HUD, VEH_ACCELERATE,
/// VEH_CAR_ACCELERATE, VEH_BRAKE, VEH_CAR_BRAKE, VEH_MOVE_LR, the three of VEH_CAR_TURN, VEH_CAR_BOOST, VEH_HEADLIGHT_NEXT,
/// VEH_SHUFFLE, VEH_DUCK, the two of VEH_QUICK_ABILITY, VEH_AUTODRIVE_TOGGLE, VEHICLE_MELEE, QUICK_SWAP_WEAPON,
/// QUICK_THROW_AIM, SWITCH_CHARACTER and VEH_BOAT_ACCELERATE.
#[rustfmt::skip]
pub const LETTERS: [u32; 28] = [
    0xD82E0BD2, 0x4A903C11, 0xE31C6A41, 0x8A4F8936, 0xA8E3F467, 0x16639D00, 0x73846677, 0xCF8A4ECA,
    0x5B9FD4E2, 0xB9F544B0, 0x6E1F639B, 0xD1887B3F, 0xF1E2852C, 0x3BD38D43, 0x07D1654C, 0x6E3C3649,
    0x31CBD5FD, 0xDE54E22B, 0xC7083798, 0x5B3690F2, 0x3E6AACF1, 0x5E46365B, 0x3D028483, 0x3E99917E,
    0x55B98C7D, 0x2BECBDEC, 0x970EED9E, 0xB341E812,
];
