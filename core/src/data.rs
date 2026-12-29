//! The gangs, the people, the guns, the vehicles and the goods. Names of models, guns and vehicles are the game's own.
//! The gun list and the numbers of a fight come from Vice Wars (MIT): see licenses/.

use crate::lang::n;

pub type Rgb = (u8, u8, u8);

/// A picture of the game's own, drawn by its name: the ones of its progress pages, twice as wide as tall, and the
/// square ones of its menus, with nothing behind the thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Art {
    pub name: &'static str,
    pub square: bool,
}

const fn wide(name: &'static str) -> Art {
    Art { name, square: false }
}
const fn square(name: &'static str) -> Art {
    Art { name, square: true }
}

pub const MATERIAL_ART: Art = square("weaponspec_tool_fuelcan_default");
pub const VEST_ART: Art = square("equipment_armor");
pub const MEDKIT_ART: Art = square("consumable_painkillers");

pub struct Faction {
    pub name: &'static str,
    /// The text of the game with the name, for the languages other than English.
    pub key: u32,
    pub color: Rgb,
    /// The figure of its places on the map.
    pub sprite: u32,
    /// The way its people fight, by the name the game gives it: some charge, some never run, some hardly aim.
    pub nature: u32,
    /// The 64-bit numbers of its people's models, from the most common on; the last one is the boss's.
    pub models: &'static [u64],
    /// The gangs it hates.
    pub foes: &'static [u8],
    pub art: Art,
}
impl Faction {
    /// The name, as the game shows it to this player.
    pub fn title(&self) -> String {
        crate::lang::place(self.name)
    }
}

pub const FACTIONS: [Faction; 8] = [
    Faction { name: "Kingfishers", key: 0xCEC8_2CE4, color: (74, 163, 223), sprite: 0x647E_18D2, nature: 0x774F_B804, models: &[KINGFISHERS, KINGFISHERS_GUARD, KINGFISHERS_BOSS], foes: &[1, 3], art: wide("grid_sml_l_gang_king") },
    Faction { name: "Kolt & Associates", key: 0xDCE0_40D9, color: (214, 164, 74), sprite: 0xE6AE_A634, nature: 0x6287_542C, models: &[KOLT, KOLT_2, KOLT], foes: &[0, 4], art: wide("grid_sml_l_gang_kolt") },
    Faction { name: "M7", key: 0x88C8_9358, color: (120, 200, 110), sprite: 0x35FE_788A, nature: 0x25AA_C0F2, models: &[M7, M7_2, M7], foes: &[6, 7], art: wide("grid_sml_l_gang_m7") },
    Faction { name: "La Polilla Negra", key: 0xB740_BD95, color: (170, 120, 210), sprite: 0xD313_BF42, nature: 0x41EF_25F0, models: &[POLILLA_GUARD, POLILLA, POLILLA_BOSS], foes: &[0, 7], art: wide("grid_sml_l_gang_lapolilla") },
    Faction { name: "Final Chapter", key: 0x0188_34FB, color: (205, 92, 72), sprite: 0x41E6_5AA9, nature: 0x40B5_EE70, models: &[CHAPTER, CHAPTER_2, CHAPTER_3], foes: &[1, 5], art: wide("grid_sml_l_gang_final") },
    Faction { name: "San4San", key: 0x31E0_9AEB, color: (232, 122, 182), sprite: 0x2E52_CD0F, nature: 0x0A40_6962, models: &[SAN4SAN, SAN4SAN_WOMAN, SAN4SAN], foes: &[4, 6], art: wide("grid_sml_l_gang_s4s") },
    Faction { name: "PTT Youngin$", key: 0x8FD3_3D86, color: (242, 205, 84), sprite: 0x8FD3_3D86, nature: 0x43BC_2ACA, models: &[YOUNGINS, YOUNGINS_2, YOUNGINS], foes: &[2, 5], art: wide("grid_sml_l_gang_ptt") },
    Faction { name: "Guardia Brothers", key: 0x6F2B_114B, color: (92, 196, 188), sprite: 0xF31B_2A2A, nature: 0xF0AC_79E1, models: &[GUARDIA_GUARD, GUARDIA, GUARDIA_BOSS], foes: &[2, 3], art: wide("grid_sml_l_gang_guardia") },
];

// Measured on the guards of each hideout; the ones with a known name are checked in the tests of the plugin.
const KINGFISHERS: u64 = 0xC678_1EFA_67D2_DAE7; // g_m_m_kingfishers_00
const KINGFISHERS_GUARD: u64 = 0x9BF5_4474_92AE_EFE2; // g_m_m_kingfishers_grd_00
const KINGFISHERS_BOSS: u64 = 0x259B_29E8_7849_AFEE; // g_m_m_kingfishers_ldr_00
const KOLT: u64 = 0xBC9F_F63E_CE77_DB3C; // g_m_m_koltandassoc_00
const KOLT_2: u64 = 0x575A_B5E9_B004_66E4; // name unknown: the number was read in the game
const M7: u64 = 0x738D_7DEA_1347_CCC9; // g_m_m_m7mara_00
const M7_2: u64 = 0x7048_25B7_38D5_9AD6; // g_m_m_m7mara_01
const POLILLA_GUARD: u64 = 0xE3A7_4C7B_8720_055E; // g_m_m_polillanegra_grd_00
const POLILLA: u64 = 0xB71C_A950_F8EA_DFE5; // g_m_m_polillanegra_00
const POLILLA_BOSS: u64 = 0x7905_F33C_CFC2_E4E3; // g_m_m_polillanegra_ldr_00
const CHAPTER: u64 = 0xF409_F72C_EE49_EDE6; // name unknown: the number was read in the game
const CHAPTER_2: u64 = 0x760B_4753_9CCB_62EF; // name unknown: the number was read in the game
const CHAPTER_3: u64 = 0x4079_B93F_4028_C7CC; // name unknown: the number was read in the game
const SAN4SAN: u64 = 0xBC50_B64D_025B_33B9; // g_m_m_san4san_00
const SAN4SAN_WOMAN: u64 = 0x3394_26C6_C267_F239; // g_f_m_san4san_00
const YOUNGINS: u64 = 0x7BF0_A848_91A9_A1CD; // name unknown: the number was read in the game
const YOUNGINS_2: u64 = 0xCD6D_751B_A086_2BF7; // name unknown: the number was read in the game
const GUARDIA_GUARD: u64 = 0x47A4_0FB3_1D87_1395; // g_m_m_guardia_grd_00
const GUARDIA: u64 = 0x3A97_8560_BD62_CDE3; // g_m_m_guardia_00
const GUARDIA_BOSS: u64 = 0xAD1E_45F8_4BBC_B6C0; // g_m_m_guardia_ldr_00

/// Who runs a place besides the gangs of the game: people nobody knows, who sell, and the player's gang.
pub const LOCALS: u8 = 8;
pub const OURS: u8 = 9;
/// The figure on the map of the places that no gang of the game has.
pub const LOCALS_SPRITE: u32 = 0x5DAB_3933;

/// The colors a gang can have. The number is a blip modifier of the game that paints both the plate of an icon and the ground
/// around it: the mod makes one like it for each color.
pub const COLORS: [(&str, Rgb, u32); 8] = [
    (n("Pink"), (249, 72, 158), 0xCE87_D36D),
    (n("Orange"), (255, 138, 61), 0x8C5D_DDC9),
    (n("Yellow"), (245, 200, 66), 0x8C5D_DDC9),
    (n("Green"), (76, 201, 122), 0x7570_A9FB),
    (n("Teal"), (52, 200, 200), 0xC41E_6431),
    (n("Blue"), (88, 146, 255), 0x2262_B668),
    (n("Purple"), (166, 114, 255), 0x3B24_9995),
    (n("Red"), (240, 78, 78), 0x2918_94AD),
];

pub struct Weapon {
    pub name: &'static str,
    pub hash: u32,
    pub price: i64,
    /// How much it counts in a fight decided away from the player.
    pub power: u32,
    pub art: Art,
}

macro_rules! weapon {
    ($name:expr, $hash:expr, $price:expr, $power:expr, $art:literal) => {
        Weapon { name: $name, hash: $hash, price: $price, power: $power, art: wide(concat!("grid_sml_l_wpn_", $art)) }
    };
}

pub const WEAPONS: [Weapon; 12] = [
    weapon!(n("Baseball Bat"), 0x29E4_8687, 50, 1, "melee_bat"),
    weapon!("Scorpio Nipper .38", 0xA0F6_D6A7, 150, 2, "pistol_civilian"),
    weapon!("Duke 1922 Pistol", 0x6370_1876, 250, 2, "pistol_service"),
    weapon!("Hawk & Little .38", 0xB094_2FB7, 300, 2, "revolver_civilian"),
    weapon!("Klose K17", 0x5875_B5DC, 450, 3, "pistol_polymer"),
    weapon!("Shrewsbury Hobo Shotgun", 0xF6A4_9C8C, 1_000, 4, "shotgun_sbs_short"),
    weapon!("Vom Feuer VF5 SMG", 0x9B87_7501, 1_200, 5, "smg_compact"),
    weapon!("Schlamm DW-9 SMG", 0x42A2_194A, 1_500, 5, "smg_combatpdw_default"),
    weapon!("Mason & Keen Shortstraw", 0xDD26_FA33, 1_800, 6, "shotgun_double_short"),
    weapon!("Girardi Super400", 0xA4C5_1AAE, 2_200, 6, "shotgun_combat_default"),
    weapon!("Kozlov KZ-59", 0x5DD5_E66D, 3_500, 8, "autorifle_assault"),
    weapon!("Duke 556", 0x298D_4E30, 5_000, 9, "autorifle_carbine"),
];
pub const VEST_PRICE: i64 = 600;
pub const MEDKIT_PRICE: i64 = 250;
/// What a vest adds to the health of who wears it.
pub const VEST: i32 = 130;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Car,
    /// Brings more material per trip.
    Van,
    /// Sells more per trip.
    Bike,
}

pub struct Ride {
    pub name: &'static str,
    pub model: &'static str,
    pub price: i64,
    pub kind: Kind,
    pub art: Art,
}

macro_rules! ride {
    ($name:expr, $model:literal, $price:expr, $kind:expr) => {
        Ride { name: $name, model: $model, price: $price, kind: $kind, art: wide(concat!("grid_sml_l_veh_", $model)) }
    };
}

/// From the game's own vehicle catalog (ui_content, PROG_VEHICLES).
pub const RIDES: [Ride; 16] = [
    ride!("Sultan", "sultan", 18_000, Kind::Car),
    ride!("Buffalo", "buffalo6", 32_000, Kind::Car),
    ride!("Baller", "baller2", 45_000, Kind::Car),
    ride!("Dominator GT", "dominator9", 48_000, Kind::Car),
    ride!("Cavalcade XL", "cavalcade3", 52_000, Kind::Car),
    ride!("Gauntlet Hellfire", "gauntlet4", 68_000, Kind::Car),
    ride!("Rumpo", "rumpo", 13_000, Kind::Van),
    ride!("Burrito", "burrito", 14_000, Kind::Van),
    ride!("Speedo", "speedo", 16_000, Kind::Van),
    ride!("Boxville", "boxville", 22_000, Kind::Van),
    ride!("Sanchez", "sanchez", 7_000, Kind::Bike),
    ride!("Manchez", "manchez", 8_500, Kind::Bike),
    ride!("Avarus", "avarus", 14_000, Kind::Bike),
    ride!("Zombie Bobber", "zombieb", 15_000, Kind::Bike),
    ride!("Nightblade", "nightblade2", 17_000, Kind::Bike),
    ride!("Double-T", "double", 21_000, Kind::Bike),
];

pub struct Good {
    pub name: &'static str,
    /// Of one unit, on the street.
    pub price: i64,
    /// Material one unit takes.
    pub takes: u32,
    /// Territories the gang needs to make it.
    pub turf: usize,
    pub art: Art,
}

pub const GOODS: [Good; 3] = [
    Good { name: n("Weed"), price: 40, takes: 1, turf: 0, art: wide("grid_sml_l_gang_crime_cmp_indwg") },
    Good { name: n("Pills"), price: 70, takes: 1, turf: 2, art: wide("grid_sml_l_gang_crime_cmp_ectsy") },
    Good { name: n("Coke"), price: 120, takes: 2, turf: 4, art: wide("grid_sml_l_gang_crime_cmp_grlab") },
];

pub struct Look {
    pub model: &'static str,
    pub woman: bool,
    /// The voices of the game that go with it.
    pub voices: &'static [u32],
}

const fn man(model: &'static str, voices: &'static [u32]) -> Look {
    Look { model, woman: false, voices }
}
const fn woman(model: &'static str, voices: &'static [u32]) -> Look {
    Look { model, woman: true, voices }
}

/// Voices of the gangs of the game, the ones that have every line the crew says: the ones of the street refuse most of them.
const WHITE_MEN: &[u32] = &[0x17B4_6964, 0x0CF5_6B20, 0x2264_349C, 0x39A5_BED6, 0x1EF2_BFDD, 0x473B_F5BD, 0x3C5A_6CB7, 0x3E0F_1F0B, 0x53FE_B230, 0x5803_293E, 0x3F18_AB7F, 0x644F_26A9];
const LATIN_MEN: &[u32] = &[0x04D9_BA6D, 0x199B_622F, 0x0B5E_123F, 0xA424_B5FC, 0x105D_9BFD, 0xA60A_B1E6, 0x3212_6191, 0xC81E_DEF4, 0x4770_9C7F, 0xD8BB_2377, 0x9589_7E0A, 0xE2E2_9B85];
const BLACK_MEN: &[u32] = &[0x0970_D51C, 0x138D_1C10, 0x10B8_3259, 0x1441_D5C3, 0x2966_3916, 0x23C7_9B3A, 0x2B07_F344, 0x287B_AF4F, 0x4951_8BE1, 0x48C7_043A, 0x6434_957A, 0x6280_43B8];
const WHITE_WOMEN: &[u32] = &[0x4BF2_CB3B, 0x2C8B_9518, 0x2BD2_8A05, 0x615C_BE28, 0x3408_ECBC, 0x39EB_DF07, 0xA3AE_413B, 0xB6E5_452C];
const LATIN_WOMEN: &[u32] = &[0x2280_F077, 0x0D8F_A297, 0x6ACA_C7A8, 0x2AD8_C1FB, 0xDC87_379E, 0x9977_309E];
const BLACK_WOMEN: &[u32] = &[0x53DE_6061, 0x36B9_29F2, 0xFEAD_3D91, 0x58BD_145F];

/// The people who can join. The men come from small gangs of the game that own no hideout, so that nobody takes one of
/// them for a rival; the rivals the mod puts on the street are men.
pub const LOOKS: [Look; 12] = [
    man("g_m_m_fap_00", BLACK_MEN),
    man("g_m_m_cashcity_00", BLACK_MEN),
    woman("g_f_m_cashcity_00", BLACK_WOMEN),
    man("g_m_m_italian_mafia_00", WHITE_MEN),
    man("g_m_m_fap_01", BLACK_MEN),
    woman("g_f_m_fap_02", WHITE_WOMEN),
    man("g_m_m_coa_cartel_00", LATIN_MEN),
    man("g_m_m_italian_mafia_01", WHITE_MEN),
    woman("g_f_m_m7mara_00", LATIN_WOMEN),
    man("g_m_m_fap_02", BLACK_MEN),
    woman("g_f_m_polillanegra_00", LATIN_WOMEN),
    man("g_m_m_italian_mafia_02", WHITE_MEN),
];

pub const MEN: [&str; 26] = [
    "Rico", "Dante", "Marcus", "Tito", "Dre", "Hector", "Nico", "Otis", "Chino", "Lamar", "Vince", "Pedro", "Kane", "Bruno", "Jamal", "Leon", "Miles",
    "Rafa", "Silas", "Tyrell", "Wade", "Xavier", "Yusuf", "Zeke", "Cruz", "Gordo",
];
pub const WOMEN: [&str; 14] =
    ["Lola", "Keisha", "Marta", "Nina", "Roxy", "Tasha", "Vera", "Bianca", "Carmen", "Dee", "Jade", "Paloma", "Sofia", "Yara"];

/// The name of who runs a place, or of a gang.
pub fn faction_name(who: u8, ours: &str) -> String {
    match FACTIONS.get(who as usize) {
        Some(f) => f.title(),
        None if who == OURS => ours.into(),
        None => crate::lang::t("Locals").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::PLACES;

    #[test]
    fn every_place_and_gang_is_complete() {
        for (i, f) in FACTIONS.iter().enumerate() {
            assert!(f.models.len() == 3 && f.models.iter().all(|m| *m > 1 << 32), "{}", f.name);
            assert!(PLACES.iter().any(|p| p.owner == i as u8), "{} has no place", f.name);
            assert!(f.foes.iter().all(|r| *r != i as u8 && FACTIONS[*r as usize].foes.contains(&(i as u8))), "{}: rivalry goes both ways", f.name);
        }
        for p in &PLACES {
            assert!(p.name.len() > 3 && p.pos.iter().all(|v| v.is_finite()) && p.owner <= LOCALS, "{}", p.name);
            assert_eq!(p.owner == LOCALS, p.price > 0, "{}", p.name);
            assert!(p.posts.iter().all(|q| (q[0] - p.pos[0]).hypot(q[1] - p.pos[1]) < 80.0), "{}", p.name);
        }
        assert!(WEAPONS.windows(2).all(|w| w[0].price < w[1].price && w[0].power <= w[1].power));
        assert!(LOOKS.iter().any(|l| l.woman) && MEN.iter().chain(&WOMEN).all(|n| n.len() <= 8));
    }
}
