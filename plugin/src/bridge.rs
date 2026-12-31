//! The link with VISE (vise.h, ABI 1.1, and the screen table of vise/game_ui.hpp) and the game functions the mod uses.

use std::collections::HashSet;
use std::ffi::{c_void, CString};
use std::sync::Mutex;
use std::time::Instant;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct View {
    pub datum: *const u8,
    pub size: usize,
}

impl View {
    pub const fn from(s: &'static str) -> Self {
        View { datum: s.as_ptr(), size: s.len() }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Handle {
    pub id: u32,
    pub generation: u32,
}

pub type Tick = extern "C" fn(*mut c_void, f64);

#[repr(C)]
pub struct Host {
    pub size: u32,
    pub largest: u16,
    pub smallest: u16,
    pub ctx: *mut c_void,
    pub log: extern "C" fn(*mut c_void, i32, View),
    pub register_tick: extern "C" fn(*mut c_void, Tick, *mut c_void, *mut Handle) -> i32,
    pub unregister_tick: extern "C" fn(*mut c_void, Handle) -> i32,
    pub query_capability: extern "C" fn(*mut c_void, View, *mut i32) -> i32,
    pub register_ui: usize,
    pub unregister_ui: usize,
    pub invoke_native: extern "C" fn(*mut c_void, u64, *mut NativeCall) -> i32,
}

#[repr(C)]
pub struct PluginInfo {
    pub size: u32,
    pub largest: u16,
    pub smallest: u16,
    pub name: View,
    pub version: View,
    pub author: View,
}

/// A call to a game function: each place is an 8-byte cell.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeCall {
    pub size: u32,
    pub how_many: u32,
    pub returned: u32,
    pub flags: u32,
    pub args: [u64; 32],
    pub ret_vals: [u64; 4],
}

pub const UI_FUNCTIONS: usize = 94;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct UiTable {
    pub size: u32,
    pub version: u32,
    pub available: u32,
    pub reserved: u32,
    pub ctx: *mut c_void,
    pub f: [usize; UI_FUNCTIONS],
}

impl UiTable {
    pub const EMPTY: UiTable = UiTable { size: 0, version: 0, available: 0, reserved: 0, ctx: std::ptr::null_mut(), f: [0; UI_FUNCTIONS] };
}

/// The places in the screen table.
pub mod screen {
    pub const NOTICE_SHOW: usize = 1;
    pub const PHONE_APP_ADD: usize = 15;
    pub const PHONE_IS_OPEN: usize = 39;
    pub const PHONE_SCREEN_RECT: usize = 40;
    pub const PHONE_APP_POLL: usize = 45;
    pub const TEXTURE_SET_REQUEST: usize = 37;
    pub const TEXTURE_SET_RELEASE: usize = 38;
    pub const MISSION_FLAG_GET: usize = 46;
    pub const SAVE_DATA_GET: usize = 49;
    pub const SAVE_DATA_SET: usize = 50;
    pub const TEXT_KEY: usize = 55;
    pub const MAP_STYLE_ADD: usize = 61;
    pub const MAP_SPRITE_ADD: usize = 63;
    pub const PHONE_HOME_APPS: usize = 67;
    pub const PICTURE_RGBA: usize = 71;
    pub const PHONE_GRID_SNAPSHOT: usize = 72;
    pub const MAP_SPRITE_SWAP: usize = 73;
    pub const TEXT_CLEAR: usize = 75;
    pub const PHONE_SCREEN_STATE: usize = 76;
    pub const PHONE_OVERLAY_SET: usize = 77;
    /// The contact that can be called: the plain one (42) does not keep its name for the messages, that say "Contact".
    pub const PHONE_CONTACT_ADD: usize = 78;
    pub const PHONE_CONTACT_REMOVE: usize = 79;
    pub const TEXT_OVERRIDE: usize = 87;
    pub const PHONE_SELECT_WATCH: usize = 88;
    pub const PHONE_SELECT_POLL: usize = 89;
    pub const PHONE_APP_DOT: usize = 92;
}

/// What a contact has besides its name (`vise_gameui_phone_contact_opts_v1`).
#[repr(C)]
pub struct ContactMore {
    pub size: u32,
    pub under: *const i8,
    pub picture: u64,
    pub choices: *const *const i8,
    pub how_many: u32,
    pub rings: i32,
}

/// What VISE knows of the phone's home screen (`vise_gameui_phone_state_v1`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HomeScreen {
    pub size: u32,
    pub is_open: u32,
    pub is_filling: u32,
    pub is_covered: u32,
    pub app: u32,
    pub kind: u32,
    /// The highlighted icon and its place; zero and -1 when VISE does not know.
    pub tile: u32,
    pub slot: i32,
    /// How many times the icons were filled, taken away and changed in any way.
    pub fills: u64,
    pub clears: u64,
    pub changes: u64,
    pub owner: u32,
    pub reserved: u32,
    pub label: [u8; 64],
}

/// The icons of the phone's home screen (`vise_gameui_phone_grid_v1`).
#[repr(C)]
pub struct PhoneGrid {
    pub size: u32,
    pub count: u32,
    pub list_changes: u32,
    pub focused: i32,
    pub inputs: u32,
    pub reserved: u32,
    pub tiles: [PhoneTile; 64],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PhoneTile {
    pub app: u32,
    pub label: u32,
    pub icon: u64,
    pub is_on: u32,
    pub has_dot: u32,
}

/// The page of the phone's home screen that shows, with what is on it (`vise_gameui_phone_home_v1`).
#[repr(C)]
pub struct PhonePage {
    pub free: u32,
    pub page: u32,
    pub pages: u32,
    pub overflow: u32,
    pub count: u32,
    pub apps: [[u32; 70]; 64],
}

/// Where an app is on the phone's home screen, with how many icons there are on that page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomePlace {
    /// VISE does not know that screen now.
    Unknown,
    /// With more apps than places, VISE makes pages: it is not on the one that shows.
    Elsewhere,
    At(i32, i32),
}

/// What is behind a figure on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    /// The one of the game's houses.
    House = 1,
    /// The one of the banks, which is also the one of the gangs of the story.
    Gang = 2,
}

/// A figure for a map icon (`vise_gameui_map_sprite_v1`). What is not used goes as zero.
#[repr(C)]
pub struct MapFigure {
    pub size: u32,
    pub signs: u32,
    pub name: *const i8,
    pub file: *const i8,
    pub px: *const u8,
    pub w: u32,
    pub h: u32,
    /// Zero is the figure alone; the others are in `Plate`.
    pub shape: u32,
    pub fitting: u32,
    pub edge: [u32; 3],
    pub mask: [*const u8; 2],
    pub mask_sides: [u32; 2],
    pub old: [u32; 2],
    pub version: *mut u32,
}

/// The style of a map icon (`vise_gameui_map_style_v1`).
#[repr(C)]
pub struct MapStyle {
    pub size: u32,
    pub signs: u32,
    pub name: *const i8,
    /// The game style everything else comes from: size, distance and where it shows.
    pub parent_style: u32,
    pub figure: u32,
    /// 0xRRGGBB of the figure and of the plate, each with its sign.
    pub colors: [u32; 2],
    pub scale: f32,
    pub category: u32,
}

/// A pad, as XInput tells it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadState {
    pub buttons: u16,
    /// The left stick, sideways and up.
    pub stick: [i16; 2],
    /// The one in the player's hands, and not the one some program makes out of the keyboard.
    pub real: bool,
}

/// What comes from outside the game: keyboard, pad, window, memory and the screen table. The tests plug in their own.
#[derive(Clone, Copy)]
pub struct Outside {
    pub key: fn(u8) -> bool,
    /// Empty without a pad.
    pub pad: fn() -> Option<PadState>,
    pub in_front: fn() -> bool,
    pub ui_table: fn(&mut UiTable) -> bool,
    pub memory: fn(u64, &mut [u8]) -> bool,
    /// Presses (true) or releases a key as if it were the player.
    pub tap: fn(u8, bool),
    /// The letter of a key on the player's keyboard, with or without Shift and AltGr, and whether it is an accent waiting for
    /// its vowel.
    pub letter: fn(u8, bool, bool) -> Option<(char, bool)>,
}

pub type V3 = [f32; 3];
/// The handle of something in the game. Never keep an object's: once deleted, it crashes the game.
pub type Id = [u64; 2];

/// The ticket of an image placed in the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Image {
    pub key_hash: u64,
    pub name: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Save {
    /// The game does not let us read yet.
    Outside,
    Empty(u64),
    Has(u64),
    /// There was a load in progress and the name was not read: what is there is unknown.
    NotRead(u64),
}

/// The time the functions of the game and of VISE took in one frame, and the one that took the longest.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cost {
    pub ms: f64,
    pub calls: u32,
    pub largest: f64,
    pub which: u64,
}

/// In `Cost`, the delivery of an image, which is not a game function.
pub const DELIVERY: u64 = 1;

/// Answers of VISE about the game's pictures: this version of the game does not do it, and there is no room right now.
pub const NOT_SUPPORTED: i32 = 3;
pub const NO_ROOM: i32 = 5;

pub struct Bridge {
    h: *const Host,
    ui_table: Option<UiTable>,
    pub outside: Outside,
    seen_topics: Mutex<HashSet<u64>>,
    pub sprites: std::cell::Cell<u32>,
    pub spent: std::cell::Cell<Cost>,
    /// The objects deleted a moment ago. The game still finds them for some frames, and using one of them crashes it.
    erased: std::cell::RefCell<Vec<(Id, Instant)>>,
}

unsafe impl Send for Bridge {}

/// What VISE takes to put a function of the mod in front of one of the game (`vise_hook_desc_v1`).
#[repr(C)]
struct Hook {
    size: u32,
    flags: u32,
    target: u64,
    detour: *const c_void,
    original: *const c_void,
    expected: *const u8,
    how_many: u32,
    reserved: u32,
}

/// Builds the cells of a call.
pub struct Args(NativeCall);

impl Args {
    pub(crate) fn new() -> Self {
        Args(NativeCall { size: std::mem::size_of::<NativeCall>() as u32, how_many: 0, returned: 0, flags: 0, args: [0; 32], ret_vals: [0; 4] })
    }
    pub(crate) fn u64(mut self, v: u64) -> Self {
        self.0.args[self.0.how_many as usize] = v;
        self.0.how_many += 1;
        self
    }
    pub(crate) fn i32(self, v: i32) -> Self {
        self.u64(v as u32 as u64)
    }
    pub(crate) fn u32(self, v: u32) -> Self {
        self.u64(v as u64)
    }
    pub(crate) fn b(self, v: bool) -> Self {
        self.u64(v as u64)
    }
    pub(crate) fn f(self, v: f32) -> Self {
        self.u64(v.to_bits() as u64)
    }
    pub(crate) fn v3(self, v: V3) -> Self {
        self.u64(v[0].to_bits() as u64 | (v[1].to_bits() as u64) << 32).u64(v[2].to_bits() as u64)
    }
    pub(crate) fn id(self, h: Id) -> Self {
        self.u64(h[0]).u64(h[1])
    }
    pub(crate) fn pointer<T>(self, p: *mut T) -> Self {
        self.u64(p as u64)
    }
}

pub(crate) fn a() -> Args {
    Args::new()
}

pub(crate) fn v3(c: [u64; 4]) -> Option<V3> {
    let v = [f32::from_bits(c[0] as u32), f32::from_bits((c[0] >> 32) as u32), f32::from_bits(c[1] as u32)];
    v.iter().all(|n| n.is_finite()).then_some(v)
}

pub(crate) fn id(c: [u64; 4]) -> Option<Id> {
    (c[0] != 0 || c[1] != 0).then_some([c[0], c[1]])
}

#[repr(C, align(16))]
pub(crate) struct Aligned16(pub(crate) [f32; 4]);

pub const WALLET: u32 = 0x96F2_DE61;
/// What BuckMe has to spend. Read only: adding here puts the bucket out of step with the game's accounts, which then
/// refuse BuckMe.
pub const BUCKME: u32 = 0x545A_A73A;

impl Bridge {
    /// # Safety
    /// `h` must be the table VISE handed over and stay valid until the mod leaves.
    pub unsafe fn new(h: *const Host, outside: Outside) -> Self {
        Bridge { h, ui_table: None, outside, seen_topics: Mutex::new(HashSet::new()), sprites: std::cell::Cell::new(0), spent: Default::default(), erased: Default::default() }
    }

    /// Puts `detour` in the place of the function of the game at `target`, which has to start with these bytes; `original` gets
    /// the way to the game's own. The answer is the one of VISE, or none when this VISE has no such thing. It takes the hook
    /// out by itself when the mod leaves.
    ///
    /// # Safety
    /// `detour` must take exactly what the function takes.
    pub unsafe fn hook(&self, target: u64, detour: *const c_void, original: &'static std::sync::atomic::AtomicUsize, start: &[u8]) -> Option<i32> {
        const REGISTER_HOOK: usize = 16 + 8 * 25;
        if self.h.is_null() || ((*self.h).size as usize) < REGISTER_HOOK + 8 {
            return None;
        }
        let register: extern "C" fn(*mut c_void, *const Hook, *mut Handle) -> i32 = std::mem::transmute(*((self.h as *const u8).add(REGISTER_HOOK) as *const usize));
        let hook = Hook {
            size: std::mem::size_of::<Hook>() as u32, flags: 0, target, detour, original: original.as_ptr() as *const c_void, expected: start.as_ptr(),
            how_many: start.len() as u32, reserved: 0,
        };
        Some(register((*self.h).ctx, &hook, &mut Handle::default()))
    }

    pub fn log_line(&self, text: &str) {
        let t = format!("vicecrew: {text}");
        unsafe { ((*self.h).log)((*self.h).ctx, 2, View { datum: t.as_ptr(), size: t.len() }) }
    }

    /// True only the first time for each subject.
    pub fn first_time(&self, topic: u64) -> bool {
        self.seen_topics.lock().map(|mut f| f.insert(topic)).unwrap_or(false)
    }

    /// Logs only once per subject.
    pub fn log_once(&self, topic: u64, text: &str) {
        if self.first_time(topic) {
            self.log_line(text);
        }
    }

    pub fn has_ui(&mut self) -> bool {
        if self.ui_table.is_none() {
            let mut t = UiTable::EMPTY;
            if (self.outside.ui_table)(&mut t) {
                self.ui_table = Some(t);
            }
        }
        self.ui_table.is_some()
    }

    fn tally(&self, which: u64, start: Instant) {
        let (g, ms) = (self.spent.get(), start.elapsed().as_secs_f64() * 1000.0);
        let (largest, which) = if ms > g.largest { (ms, which) } else { (g.largest, g.which) };
        self.spent.set(Cost { ms: g.ms + ms, calls: g.calls + 1, largest, which });
    }

    pub(crate) fn invoke(&self, function: u64, args: Args) -> Option<[u64; 4]> {
        let mut c = args.0;
        let start = Instant::now();
        let r = unsafe { ((*self.h).invoke_native)((*self.h).ctx, function, &mut c) };
        self.tally(function, start);
        if r != 0 {
            self.log_once(function, &format!("function {function:016X} answered {r}"));
            return None;
        }
        Some(c.ret_vals)
    }

    // The game ---------------------------------------------------------------------------------------------------------

    pub fn frame(&self) -> Option<i32> {
        self.invoke(0x030E_FF3E_8820_56A7, a()).map(|c| c[0] as i32)
    }
    pub fn player_ped(&self) -> Option<Id> {
        self.invoke(0x6471_F11F_F69D_8A77, a()).and_then(id)
    }
    pub fn pos(&self, h: Id) -> Option<V3> {
        self.invoke(0x6C66_0BB2_5792_A0F9, a().id(h).b(true)).and_then(v3)
    }
    /// In radians.
    pub fn heading(&self, h: Id) -> Option<f32> {
        self.invoke(0x91D0_AAF8_3DCF_226A, a().id(h)).map(|c| f32::from_bits(c[0] as u32)).filter(|v| v.is_finite())
    }
    /// Which way the camera of the game looks, in radians: the heading, and how far up.
    pub fn camera(&self) -> Option<(f32, f32)> {
        self.invoke(0xA7D6_A859_FDAD_2D4A, a().i32(2)).and_then(v3).map(|turn| (turn[2], turn[0]))
    }
    /// The heading goes from half a turn to the left to half a turn to the right of where the player faces.
    pub fn turn_camera(&self, from_player: f32, up: f32) {
        self.invoke(0x19A2_2EB7_9460_2C16, a().f(from_player).f(up));
    }
    pub fn set_heading(&self, h: Id, heading: f32) {
        self.invoke(0xBA3B_9AE4_30D4_63F9, a().id(h).f(heading));
    }
    pub fn set_position(&self, h: Id, p: V3) {
        self.invoke(0x53E2_5C7A_DC65_CCAE, a().id(h).v3(p).b(false).b(false).b(false).f(0.0));
    }
    pub fn freeze(&self, h: Id) {
        self.invoke(0x294E_68AB_8261_0485, a().id(h).b(true));
    }
    /// Nobody finds anything in it: the game does not offer to open it.
    pub fn empty_it(&self, h: Id) {
        self.invoke(0x7001_6772_9430_A0C2, a().id(h).b(true));
    }
    pub fn interior_of(&self, h: Id) -> i32 {
        self.invoke(0xA89B_909E_4BE8_9767, a().id(h)).map_or(0, |c| c[0] as i32)
    }
    /// The interior at this place on the map; 0 is none.
    pub fn interior_at(&self, p: V3) -> i32 {
        self.invoke(0xA3B9_6F8F_322C_9361, a().v3(p)).map_or(0, |c| c[0] as i32)
    }
    /// The name, a 64-bit code, and the place of a loaded interior. Empty if the game filled in nothing.
    pub fn interior_record(&self, interior: i32) -> Option<(u64, V3)> {
        let (mut pos, mut name) = (Aligned16([0.0; 4]), [0u64; 2]);
        self.invoke(0xC3D4_FD79_7BAE_1782, a().i32(interior).pointer(&mut pos).pointer(&mut name))?;
        let v = [pos.0[0], pos.0[1], pos.0[2]];
        (name[0] != 0 && v.iter().all(|n| n.is_finite())).then_some((name[0], v))
    }
    /// The room of an interior someone or something is in, as the game calls it; 0 is none. A thing that was moved only
    /// has it some frames later.
    pub fn room_of(&self, h: Id) -> u32 {
        self.invoke(0x14AD_5039_F891_B91F, a().id(h)).map_or(0, |c| c[0] as u32)
    }
    /// What the game thinks is out of the interior is not drawn from the inside. Without the room this does nothing.
    pub fn put_in_room(&self, h: Id, interior: i32, room: u32) {
        self.invoke(0xB368_96BA_43D6_5676, a().id(h).i32(interior).u64(room as u64));
    }
    pub fn minutes(&self) -> Option<i64> {
        let h = self.invoke(0x3D4E_6E66_37D3_0DF7, a())?[0] as i32;
        let m = self.invoke(0x47DC_2440_B1E9_DDCE, a())?[0] as i32;
        ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h * 60 + m) as i64)
    }
    pub fn ground(&self, p: V3) -> Option<f32> {
        let (mut z, mut normal) = (Aligned16([0.0; 4]), Aligned16([0.0; 4]));
        let c = self.invoke(0x9CE6_1954_D5D6_3565, a().v3(p).pointer(&mut z).pointer(&mut normal))?;
        (c[0] as u32 != 0 && z.0[0].is_finite()).then_some(z.0[0])
    }
    /// Width and height of the screen, in pixels.
    pub fn resolution(&self) -> Option<(f32, f32)> {
        let (mut w, mut h) = ([0i32; 4], [0i32; 4]);
        self.invoke(0xB7AE_79EB_148B_BA50, a().pointer(&mut w).pointer(&mut h))?;
        ((320..=16384).contains(&w[0]) && (200..=16384).contains(&h[0])).then_some((w[0] as f32, h[0] as f32))
    }
    pub fn game_base(&self) -> u64 {
        self.invoke(0x5649_5345_4742_4153, a()).map_or(0, |c| c[0])
    }

    /// Copies this much of our own memory; false when it is not there.
    pub fn read(&self, pos: u64, to: &mut [u8]) -> bool {
        pos != 0 && (self.outside.memory)(pos, to)
    }

    // Objects ----------------------------------------------------------------------------------------------------------

    pub fn model_exists(&self, model: u64) -> bool {
        self.invoke(0xF848_F103_C6D3_7271, a().u64(model)).map_or(true, |c| c[0] as u32 != 0)
    }
    pub fn create(&self, model: u64, p: V3) -> bool {
        self.invoke(0x5649_5345_4352_4F31, a().u64(model).v3(p).b(false)).is_some_and(|c| c[0] as i32 == 1)
    }
    pub fn find_first(&self, model: u64, p: V3, radius: f32) -> Option<Id> {
        [true, false].iter().find_map(|scripted| self.closest(model, p, radius, *scripted)).filter(|h| self.erased.borrow().iter().all(|(e, _)| e != h))
    }
    fn closest(&self, model: u64, p: V3, radius: f32, scripted: bool) -> Option<Id> {
        self.invoke(0xB6C9_BC96_1EBC_05DD, a().v3(p).f(radius).u64(model).u64(0).b(scripted)).and_then(id)
    }
    /// To be erased: only what a script made. The streets have their own jerrycans and toolboxes.
    pub fn find_ours(&self, model: u64, p: V3, radius: f32) -> Option<Id> {
        let h = self.find_first(model, p, radius)?;
        let ours = self.is_of_script(h);
        self.log_once(0x980 + ours as u64, &format!("thing of model {model:016X} to be taken out; made by a script: {ours}"));
        ours.then_some(h)
    }
    pub fn erase(&self, h: Id) {
        let mut erased = self.erased.borrow_mut();
        erased.retain(|(_, at)| at.elapsed().as_secs() < 3);
        erased.push((h, Instant::now()));
        let mut h = h;
        self.invoke(0x78DD_3D9C_6CE6_EBD9, a().pointer(&mut h));
    }

    // Prompts ----------------------------------------------------------------------------------------------------------

    /// At a point of the world.
    pub fn prompt_new(&self, p: V3, text: &str) -> Option<i32> {
        let c = self.invoke(0x8035_4D9F_D1E3_C19F, a().u32(0x8646_6347).v3(p).id([0, 0]).v3([0.0; 3]).b(false).b(false).i32(0).b(false))?;
        let n = c[0] as i32;
        if n == 0 {
            return None;
        }
        let t = CString::new(text).unwrap_or_default();
        self.invoke(0x5649_5345_4950_5431, a().i32(n).pointer(t.as_ptr() as *mut i8));
        self.invoke(0x1E21_83CF_A847_6A5B, a().i32(n));
        Some(n)
    }
    /// In this frame, no prompt of this kind answers to its key: the shelves of the stores use the same.
    pub fn hush_prompts(&self) {
        self.invoke(0xBB8C_F526_75D3_F118, a().u32(0x8646_6347));
    }
    pub fn prompt_pressed(&self, n: i32) -> bool {
        self.invoke(0xBBCA_C00C_33D6_CC3C, a().i32(n)).is_some_and(|c| c[0] as u32 != 0)
    }
    pub fn prompt_exists(&self, n: i32) -> bool {
        self.invoke(0xBF30_72E0_CFFA_E89E, a().i32(n)).is_some_and(|c| c[0] as u32 != 0)
    }
    pub fn prompt_remove(&self, n: i32) {
        if self.prompt_exists(n) {
            self.invoke(0x00F6_E261_8E1D_85F7, a().i32(n));
        }
    }

    // Options for who the player faces ---------------------------------------------------------------------------------

    /// One line with a key in the game's own list of what can be done. The text goes by its key: see `text_key`. `ring`: the
    /// key is held for this many milliseconds, with the ring of the game around it.
    pub fn option_new(&self, action: u32, text: u32, ring: Option<i32>) -> Option<i32> {
        /// What VISE gives to its own (its docs, `ui/prompts.md`).
        const TYPES: [i32; 2] = [7, 17];
        /// Above the ones the game puts there.
        const ABOVE: i32 = 4;
        let n = self.invoke(0xA5AE_6BE6_FB06_821B, a())?[0] as i32;
        if n == 0 {
            return None;
        }
        for t in TYPES {
            self.invoke(0x6406_DC4E_0B5A_3BAF, a().i32(n).i32(t));
        }
        self.invoke(0x6B5F_7DA7_4ACA_D48B, a().i32(n).u32(action));
        match ring {
            None => self.invoke(0x6688_8BE4_3399_A986, a().i32(n).i32(0)),
            Some(ms) => self.invoke(0x8790_E747_CED6_6069, a().i32(n).i32(ms)),
        };
        self.invoke(0x62CF_E87A_B90C_8339, a().i32(n).u32(text));
        self.invoke(0x2F2E_9D76_35DB_0AD7, a().i32(n).i32(ABOVE));
        self.invoke(0x5DD5_2746_0855_D969, a().i32(n));
        Some(n)
    }
    pub fn option_exists(&self, n: i32) -> bool {
        self.invoke(0x22EA_7656_CB8B_9604, a().i32(n)).is_some_and(|c| c[0] as u32 & 0xFF != 0)
    }
    /// True for one frame.
    pub fn option_pressed(&self, n: i32) -> bool {
        self.invoke(0xE2C0_533A_D878_339E, a().i32(n)).is_some_and(|c| c[0] as u32 & 0xFF != 0)
    }
    /// The ring of a held one closed.
    pub fn option_filled(&self, n: i32) -> bool {
        self.invoke(0xBF10_F9E8_1F09_A0F9, a().i32(n)).is_some_and(|c| c[0] as u32 & 0xFF != 0)
    }
    /// False means to try again in another frame: the ticks come from more than one script, and each has its own.
    pub fn option_remove(&self, n: i32) -> bool {
        if self.option_exists(n) {
            self.invoke(0xB2EC_30A6_FF12_1772, a().i32(n));
        }
        !self.option_exists(n)
    }
    /// The player holds the key or the button of this action. It answers for any pad the game reads, and no longer in a
    /// frame where the action was disabled.
    pub fn is_held(&self, action: u32) -> bool {
        self.invoke(0x6A8D_A5B5_0C5D_E432, a().i32(0).u32(action)).is_some_and(|c| c[0] as u32 & 0xFF != 0)
    }
    /// Where a point of the world is on the screen, in parts of it. None when it is outside.
    pub fn on_screen(&self, p: V3) -> Option<[f32; 2]> {
        let (mut x, mut y) = ([0f32; 4], [0f32; 4]);
        self.invoke(0x710E_F4BD_4C63_7E9D, a().v3(p).pointer(&mut x).pointer(&mut y))?;
        let at = unsafe { [std::ptr::read_volatile(&x[0]), std::ptr::read_volatile(&y[0])] };
        at.iter().all(|v| v.is_finite() && *v > 0.0 && *v < 1.0).then_some(at)
    }

    // Map icons --------------------------------------------------------------------------------------------------------

    /// A fixed icon at this point of the map. The number comes back even if the style draws nothing: only the screen
    /// proves it.
    pub fn icon_new(&self, style: u32, p: V3) -> Option<i32> {
        self.invoke(0x0969_2FFD_AAB2_62AC, a().u32(style).v3(p)).map(|c| c[0] as i32).filter(|n| *n != 0)
    }
    /// Adds one of the blip modifiers of the game (blip_data), or a style of the mod: what it says goes over the style of the
    /// icon.
    pub fn icon_with(&self, n: i32, modifier: u32) -> bool {
        self.invoke(0x40E9_21D0_99D2_C9B5, a().i32(n).u32(modifier)).is_some_and(|c| c[0] as u32 & 0xFF != 0)
    }
    pub fn icon_without(&self, n: i32, modifier: u32) {
        self.invoke(0xC287_3E90_4FA6_2842, a().i32(n).u32(modifier));
    }
    /// Another figure for an icon that is on the map, with the name it had.
    pub fn icon_figure(&self, n: i32, figure: u32) {
        self.invoke(0xF812_ADA3_8B08_B2CD, a().i32(n).u32(figure).b(false));
    }
    pub fn icon_name(&self, n: i32, key_hash: u32) {
        self.invoke(0xDDBB_343E_2839_E45E, a().i32(n).u32(key_hash));
    }
    /// Where the icon is, whichever script it belongs to. The game answers zero for what does not exist.
    pub fn icon_where(&self, n: i32) -> Option<V3> {
        self.invoke(0x6842_59FC_DFE3_CE68, a().i32(n)).and_then(v3).filter(|p| *p != [0.0; 3])
    }
    /// Only the script that placed the icon removes it, and the ticks come from more than one: false means try again
    /// in another frame.
    pub fn icon_remove(&self, n: i32) -> bool {
        let mut n = n;
        self.invoke(0xB855_5AB5_0D3C_3625, a().pointer(&mut n));
        unsafe { std::ptr::read_volatile(&n) == 0 }
    }

    /// The game's own icon of one of its places, with the card it has: on the map or not.
    pub fn hide_place(&self, id: u32, yes: bool) {
        self.invoke(0x4B59_29AF_D4A6_BC22, a().u32(id).b(yes));
    }
    /// How much the player knows of the place: see `official`.
    pub fn place_state(&self, id: u32) -> i32 {
        self.invoke(0xAD99_F2BE_BF0B_1BA8, a().u32(id)).map_or(0, |c| c[0] as i32)
    }
    pub fn place_is_hidden(&self, id: u32) -> bool {
        self.invoke(0xD1BB_E23B_A6FE_756F, a().u32(id)).is_some_and(|c| c[0] as u32 & 0xFF != 0)
    }

    // Money ------------------------------------------------------------------------------------------------------------

    /// Adds to a money bucket (0 only reads) and returns what is left.
    pub fn bucket(&self, which: u32, checksum: i64) -> Option<i64> {
        self.invoke(0x5649_5345_4341_5331, a().u32(which).u64(checksum as u64)).map(|c| c[0] as i64).filter(|v| *v >= 0)
    }
    /// Pays with BuckMe through the game's own transaction: the amount paid, 0 if there is no balance, -1 if it is
    /// busy.
    pub fn debit_bank(&self, value: i64) -> i64 {
        self.invoke(0x5649_5345_424B_4442, a().u64(value as u64)).map_or(0, |c| c[0] as i64)
    }

    // Controls and drawing ---------------------------------------------------------------------------------------------

    /// In this frame, the key of this action does nothing else in the game.
    pub fn only_for(&self, action: u32) {
        self.invoke(0x11D6_124E_121B_891A, a().i32(0).u32(action));
    }
    pub fn disable_control(&self, action: u32) {
        self.invoke(0xF863_0943_0166_4992, a().i32(0).u32(action).b(false));
    }
    /// As if the player pressed the game's Back in the next frame.
    fn press_on_pad(&self, action: u32) {
        self.invoke(0x045C_4FA1_175D_A798, a().i32(0).u32(action).f(1.0));
    }
    pub fn back_on_pad(&self) {
        self.press_on_pad(0x3085_88E6);
    }
    pub fn phone_on_pad(&self) {
        self.press_on_pad(crate::controls::PHONE);
    }
    pub fn draw_order(&self, order: i32) {
        self.invoke(0xE374_C7EB_3033_87C6, a().i32(order));
    }
    /// Draws an image; position and size in fractions of the screen, by the top corner.
    /// `uv` is the piece of it that shows: left, top, right and bottom, from 0 to 1.
    pub fn draw(&self, i: Image, [x, y, w, h]: [f32; 4], uv: [f32; 4]) {
        self.sprites.set(self.sprites.get() + 1);
        self.invoke(0x9F47_B86C_D5A2_8148, a().u64(i.key_hash).u32(i.name).f(x + w / 2.0).f(y + h / 2.0).f(w).f(h).f(0.0)
            .i32(255).i32(255).i32(255).i32(255).f(uv[0]).f(uv[1]).f(uv[2]).f(uv[3]));
    }
    /// Draws a picture of the game's own, that `picture_load` already said to be in memory.
    pub fn draw_picture(&self, key_hash: u64, [x, y, w, h]: [f32; 4], uv: [f32; 4]) {
        self.sprites.set(self.sprites.get() + 1);
        self.invoke(0x8D4D_B9B0_A2CE_7065, a().u64(key_hash).u64(key_hash).f(x + w / 2.0).f(y + h / 2.0).f(w).f(h).f(0.0)
            .i32(255).i32(255).i32(255).i32(255).f(uv[0]).f(uv[1]).f(uv[2]).f(uv[3]));
    }

    // Object screens ---------------------------------------------------------------------------------------------------

    /// A new screen, only for the mod, with its sides in pixels. A false flag gives one outside the game's own count:
    /// with a true one the game may hand over the number of the phone's own screen.
    pub fn create_screen(&self, [w, h]: [i32; 2]) -> Option<i32> {
        const FORMAT: i32 = 0x1C;
        self.invoke(0x1C97_BB4B_5767_1734, a().i32(w).i32(h).i32(FORMAT).b(false)).map(|c| c[0] as i32).filter(|n| *n > 0)
    }
    pub fn destroy_screen(&self, screen: i32) {
        self.invoke(0xB349_B422_3936_5CDF, a().i32(screen));
    }
    /// The screen the game made for an object. It always answers that one, even with another attached to it.
    pub fn object_screen(&self, h: Id) -> i32 {
        self.invoke(0x05DB_53CE_80F9_4EE6, a().id(h).i32(0)).map_or(0, |c| c[0] as i32)
    }
    pub fn attach_screen(&self, h: Id, screen: i32) {
        self.invoke(0x8322_B519_6D98_C143, a().id(h).i32(0).i32(screen));
    }
    /// The next drawings go to this screen; 0 is the game's.
    pub fn draw_on_screen(&self, screen: i32) {
        self.invoke(0xD72A_98A8_1AAF_321E, a().i32(screen));
    }

    // The phone in the player's hand -----------------------------------------------------------------------------------

    /// The object the game says the player has: 0 the one of the current action, 1 the one in the main hand, 2 in the
    /// right hand, 3 in the left.
    pub fn with_the_player(&self, who: Id, which: usize) -> Option<Id> {
        match which {
            0 => self.invoke(0x58EB_2497_FA5F_EFF1, a().id(who).i32(0)),
            1 => self.invoke(0x4B9A_8E71_9260_63E3, a().id(who)),
            2 => self.invoke(0x562E_4C2A_72A2_0A2F, a().id(who)),
            _ => self.invoke(0xECDA_45FE_2912_BC38, a().id(who)),
        }
        .and_then(id)
    }
    pub fn model_of(&self, h: Id) -> u64 {
        self.invoke(0x6DEF_2C9A_2589_560C, a().id(h)).map_or(0, |c| c[0])
    }
    pub fn phone_model(&self, who: Id) -> u64 {
        self.invoke(0xC9C4_698B_3094_82AE, a().id(who)).map_or(0, |c| c[0])
    }
    pub fn put_phone_away(&self, who: Id) {
        self.invoke(0xC0E4_642E_6547_8112, a().id(who).i32(-1));
    }
    pub fn close_phone(&self, who: Id) {
        self.invoke(0x90BB_F180_2913_0F9D, a().id(who).b(false).b(false));
    }

    // Game texts -------------------------------------------------------------------------------------------------------

    /// The number the game gives to the language it is in, for the log.
    pub fn language_number(&self) -> u32 {
        self.invoke(0x397C_A033_246E_825A, a()).map_or(0, |c| c[0] as u32)
    }
    /// The text in the player's language; empty while the game has not loaded it.
    pub fn game_text(&self, key_hash: u32) -> Option<String> {
        let mut d = [0u8; 512];
        let n = self.invoke(0x5649_5345_5458_4C47, a().u32(key_hash).pointer(d.as_mut_ptr()).i32(d.len() as i32))?[0] as i32;
        let d = d.get(..usize::try_from(n).ok()?)?;
        let d = d.split(|b| *b == 0).next()?;
        (!d.is_empty()).then(|| String::from_utf8_lossy(d).into_owned())
    }

    // VISE screens -----------------------------------------------------------------------------------------------------

    pub(crate) fn from_table(&self, i: usize) -> Option<(*mut c_void, usize)> {
        let t = self.ui_table.as_ref()?;
        let fits = t.size as usize >= std::mem::offset_of!(UiTable, f) + 8 * (i + 1);
        (fits && t.f[i] != 0).then_some((t.ctx, t.f[i]))
    }

    pub(crate) fn succeeded(&self, which: &str, r: i32) -> bool {
        if r != 0 {
            self.log_once(name_hash(which) ^ r as u64, &format!("{which} answered {r}"));
        }
        r == 0
    }

    pub fn image(&self, name: &str, w: usize, h: usize, px: &[u8]) -> Option<Image> {
        let (ctx, f) = self.from_table(screen::PICTURE_RGBA)?;
        let f: extern "C" fn(*mut c_void, *const i8, u32, u32, *const u8, usize, *mut u64) -> i32 = unsafe { std::mem::transmute(f) };
        let n = CString::new(name).ok()?;
        let mut key_hash = 0;
        let start = Instant::now();
        let r = f(ctx, n.as_ptr(), w as u32, h as u32, px.as_ptr(), px.len(), &mut key_hash);
        self.tally(DELIVERY, start);
        (self.succeeded("picture_rgba", r) && key_hash != 0).then(|| Image { key_hash, name: joaat(name) })
    }

    /// Asks the game for one of its pictures and holds it until `picture_free`. True when it can be drawn; the error is the
    /// one of VISE.
    pub fn picture_load(&self, key_hash: u64) -> Result<bool, i32> {
        let Some((ctx, f)) = self.from_table(screen::TEXTURE_SET_REQUEST) else { return Err(NOT_SUPPORTED) };
        let f: extern "C" fn(*mut c_void, u64, *mut i32) -> i32 = unsafe { std::mem::transmute(f) };
        let mut loaded = 0;
        let start = Instant::now();
        let r = f(ctx, key_hash, &mut loaded);
        self.tally(DELIVERY, start);
        if r == 0 { Ok(loaded != 0) } else { Err(r) }
    }
    /// The ones the game had loaded by itself were not held, and VISE says so.
    pub fn picture_free(&self, key_hash: u64) {
        if let Some((ctx, f)) = self.from_table(screen::TEXTURE_SET_RELEASE) {
            let f: extern "C" fn(*mut c_void, u64) -> i32 = unsafe { std::mem::transmute(f) };
            f(ctx, key_hash);
        }
    }

    /// A notice in the corner, like the game's.
    pub fn notify(&self, title: &str, body: &str, image: u64) {
        const TILE: i32 = 4;
        const MESSAGE: i32 = 1;
        let Some((ctx, f)) = self.from_table(screen::NOTICE_SHOW) else { return };
        let f: extern "C" fn(*mut c_void, i32, *const i8, *const i8, u64, f32, *const *const i8, u32, *mut u32) -> i32 = unsafe { std::mem::transmute(f) };
        let (t, c) = (CString::new(title).unwrap_or_default(), CString::new(body).unwrap_or_default());
        let mut n = 0;
        let r = f(ctx, TILE, t.as_ptr(), c.as_ptr(), image, 7.0, std::ptr::null(), 0, &mut n);
        if !self.succeeded("notice_show (card)", r) {
            self.succeeded("notice_show (message)", f(ctx, MESSAGE, t.as_ptr(), c.as_ptr(), 0, 7.0, std::ptr::null(), 0, &mut n));
        }
    }

    pub fn app(&self, name: &str, title: &str, icon: u64) -> Option<u32> {
        const IN_ROW: i32 = 7;
        let (ctx, f) = self.from_table(screen::PHONE_APP_ADD)?;
        let f: extern "C" fn(*mut c_void, *const i8, *const i8, u64, *mut u32) -> i32 = unsafe { std::mem::transmute(f) };
        let (n, t) = (CString::new(name).ok()?, CString::new(title).ok()?);
        let mut who = 0;
        let r = f(ctx, n.as_ptr(), t.as_ptr(), icon, &mut who);
        ((r == IN_ROW || self.succeeded("phone_app_add", r)) && who != 0).then_some(who)
    }
    pub fn app_opened(&self, who: u32) -> bool {
        let Some((ctx, f)) = self.from_table(screen::PHONE_APP_POLL) else { return false };
        let f: extern "C" fn(*mut c_void, u32, *mut u32) -> i32 = unsafe { std::mem::transmute(f) };
        let mut did_open = 0;
        f(ctx, who, &mut did_open) == 0 && did_open != 0
    }
    pub fn app_dot(&self, who: u32, is_on: bool) {
        if let Some((ctx, f)) = self.from_table(screen::PHONE_APP_DOT) {
            let f: extern "C" fn(*mut c_void, u32, i32) -> i32 = unsafe { std::mem::transmute(f) };
            self.succeeded("phone_app_dot", f(ctx, who, is_on as i32));
        }
    }
    pub fn app_on_screen(&self, who: u32, is_on: bool) {
        if let Some((ctx, f)) = self.from_table(screen::PHONE_OVERLAY_SET) {
            let f: extern "C" fn(*mut c_void, u32, i32, *const i8) -> i32 = unsafe { std::mem::transmute(f) };
            let name = c"ViceCrew";
            let r = f(ctx, who, is_on as i32, if is_on { name.as_ptr() as *const i8 } else { std::ptr::null() });
            if is_on {
                self.succeeded("phone_overlay_set", r);
            }
        }
    }
    pub fn phone_open(&self) -> bool {
        let Some((ctx, f)) = self.from_table(screen::PHONE_IS_OPEN) else { return false };
        let f: extern "C" fn(*mut c_void, *mut i32) -> i32 = unsafe { std::mem::transmute(f) };
        let mut n = 0;
        f(ctx, &mut n) == 0 && n != 0
    }
    /// The phone's home screen, while it is open.
    pub fn home_screen(&self) -> Option<HomeScreen> {
        let (ctx, f) = self.from_table(screen::PHONE_SCREEN_STATE)?;
        let f: extern "C" fn(*mut c_void, *mut HomeScreen) -> i32 = unsafe { std::mem::transmute(f) };
        let mut s: HomeScreen = unsafe { std::mem::zeroed() };
        s.size = std::mem::size_of::<HomeScreen>() as u32;
        (self.succeeded("phone_screen_state", f(ctx, &mut s)) && s.is_open != 0).then_some(s)
    }
    pub fn home_place(&self, app: u32) -> HomePlace {
        let Some((ctx, f)) = self.from_table(screen::PHONE_GRID_SNAPSHOT) else { return HomePlace::Unknown };
        let f: extern "C" fn(*mut c_void, *mut PhoneGrid) -> i32 = unsafe { std::mem::transmute(f) };
        let mut g: PhoneGrid = unsafe { std::mem::zeroed() };
        g.size = std::mem::size_of::<PhoneGrid>() as u32;
        if f(ctx, &mut g) != 0 {
            return HomePlace::Unknown;
        }
        let tiles = &g.tiles[..(g.count as usize).min(64)];
        tiles.iter().position(|t| t.app == app).map_or(HomePlace::Elsewhere, |i| HomePlace::At(i as i32, tiles.len() as i32))
    }
    /// The page of the phone's home screen that shows, from 0, and how many there are.
    pub fn home_pages(&self) -> Option<(u32, u32)> {
        let (ctx, f) = self.from_table(screen::PHONE_HOME_APPS)?;
        let f: extern "C" fn(*mut c_void, *mut PhonePage) -> i32 = unsafe { std::mem::transmute(f) };
        let mut s: PhonePage = unsafe { std::mem::zeroed() };
        (f(ctx, &mut s) == 0).then_some((s.page, s.pages))
    }
    /// While on, the phone's home screen does not get this button press: it belongs to the mod's screen. Every "on"
    /// needs an "off", or the phone stops responding.
    pub fn phone_lock(&self, keypress: u32, on: bool) -> bool {
        let Some((ctx, f)) = self.from_table(screen::PHONE_SELECT_WATCH) else { return false };
        let f: extern "C" fn(*mut c_void, u32, i32) -> i32 = unsafe { std::mem::transmute(f) };
        self.succeeded("phone_select_watch", f(ctx, keypress, on as i32))
    }
    /// How many of these presses VISE held since the last question.
    pub fn held_presses(&self, keypress: u32) -> Option<u32> {
        let (ctx, f) = self.from_table(screen::PHONE_SELECT_POLL)?;
        let f: extern "C" fn(*mut c_void, u32, *mut u32) -> i32 = unsafe { std::mem::transmute(f) };
        let mut n = 0;
        (f(ctx, keypress, &mut n) == 0).then_some(n)
    }
    /// Where the phone glass is, in fractions of the screen: x, y, width and height.
    pub fn phone_glass(&self) -> [f32; 4] {
        const DEFAULT: [f32; 4] = [0.775, 0.445, 0.175, 0.485];
        let Some((ctx, f)) = self.from_table(screen::PHONE_SCREEN_RECT) else { return DEFAULT };
        let f: extern "C" fn(*mut c_void, *mut f32, *mut f32, *mut f32, *mut f32) -> i32 = unsafe { std::mem::transmute(f) };
        let mut r = [0.0f32; 4];
        let [x, y, w, h] = &mut r;
        let ok = f(ctx, x, y, w, h) == 0;
        if ok && r.iter().all(|v| (0.0..=1.0).contains(v)) && r[2] > 0.02 && r[3] > 0.05 { r } else { DEFAULT }
    }

    /// What the game's save keeps for the mod.
    pub fn save_read(&self, name: &str, data: &mut Vec<u8>) -> Save {
        let Some((ctx, f)) = self.from_table(screen::SAVE_DATA_GET) else { return Save::Outside };
        let f: extern "C" fn(*mut c_void, *const i8, *mut u64, *mut u8, u32, *mut u32, *mut i32) -> i32 = unsafe { std::mem::transmute(f) };
        let n = CString::new(name).unwrap_or_default();
        let (mut generation, mut text_size, mut has) = (0, 0, 0);
        data.resize(4096, 0);
        let r = f(ctx, n.as_ptr(), &mut generation, data.as_mut_ptr(), 4096, &mut text_size, &mut has);
        if !self.succeeded("save_data_get", r) {
            return Save::Outside;
        }
        data.truncate(text_size as usize);
        match has {
            1 => Save::Has(generation),
            0 => Save::Empty(generation),
            _ => Save::NotRead(generation),
        }
    }
    pub fn save_write(&self, name: &str, generation: u64, data: &str) -> bool {
        let Some((ctx, f)) = self.from_table(screen::SAVE_DATA_SET) else { return false };
        let f: extern "C" fn(*mut c_void, *const i8, u64, *const u8, u32) -> i32 = unsafe { std::mem::transmute(f) };
        let n = CString::new(name).unwrap_or_default();
        self.succeeded("save_data_set", f(ctx, n.as_ptr(), generation, data.as_ptr(), data.len() as u32))
    }

    /// Gives the map a square figure, which comes out on this plate of the game.
    pub fn map_figure(&self, name: &str, plate: Plate, side: usize, px: &[u8]) -> Option<u32> {
        let (ctx, f) = self.from_table(screen::MAP_SPRITE_ADD)?;
        let f: extern "C" fn(*mut c_void, *const MapFigure, *mut u32) -> i32 = unsafe { std::mem::transmute(f) };
        let n = CString::new(name).ok()?;
        assert_eq!(px.len(), side * side * 4);
        let record = MapFigure {
            size: std::mem::size_of::<MapFigure>() as u32, signs: 0, name: n.as_ptr(), file: std::ptr::null(), px: px.as_ptr(),
            w: side as u32, h: side as u32, shape: plate as u32, fitting: 0, edge: [0; 3], mask: [std::ptr::null(); 2], mask_sides: [0; 2],
            old: [0; 2], version: std::ptr::null_mut(),
        };
        let mut figure = 0;
        (self.succeeded("map_sprite_add", f(ctx, &record, &mut figure)) && figure != 0).then_some(figure)
    }
    /// Wherever the game uses this figure of its own, it draws this one of the mod instead; zero gives its own back.
    pub fn map_figure_for(&self, own: u32, figure: u32) -> bool {
        let Some((ctx, f)) = self.from_table(screen::MAP_SPRITE_SWAP) else { return false };
        let f: extern "C" fn(*mut c_void, u32, u32) -> i32 = unsafe { std::mem::transmute(f) };
        self.succeeded("map_sprite_swap", f(ctx, own, figure))
    }
    /// An icon style equal to the game's, with another figure and the plate in this color.
    /// With `figure` 0 the drawing is the one of the parent, painted with the color; with a figure, the color is of the plate.
    pub fn map_style(&self, name: &str, parent_style: u32, figure: u32, color: u32) -> Option<u32> {
        const FIGURE_COLOR: u32 = 1;
        const PLATE_COLOR: u32 = 2;
        let (signs, colors) = if figure == 0 { (FIGURE_COLOR | PLATE_COLOR, [color, color]) } else { (PLATE_COLOR, [0, color]) };
        let (ctx, f) = self.from_table(screen::MAP_STYLE_ADD)?;
        let f: extern "C" fn(*mut c_void, *const MapStyle, *mut u32) -> i32 = unsafe { std::mem::transmute(f) };
        let n = CString::new(name).ok()?;
        let record = MapStyle {
            size: std::mem::size_of::<MapStyle>() as u32, signs, name: n.as_ptr(), parent_style, figure, colors, scale: 0.0, category: 0,
        };
        let mut style = 0;
        (self.succeeded("map_style_add", f(ctx, &record, &mut style)) && style != 0).then_some(style)
    }
    /// The key of a free text, for the game functions that only take a key.
    pub fn text_key(&self, text: &str) -> Option<u32> {
        let (ctx, f) = self.from_table(screen::TEXT_KEY)?;
        let f: extern "C" fn(*mut c_void, *const i8, *mut u32) -> i32 = unsafe { std::mem::transmute(f) };
        let t = CString::new(text).ok()?;
        let mut key_hash = 0;
        (self.succeeded("text_key", f(ctx, t.as_ptr(), &mut key_hash)) && key_hash != 0).then_some(key_hash)
    }

    /// Puts this text under a key, of the game or of the mod, until `restore_text`. VISE accepts from 1 to 255 bytes.
    pub fn override_text(&self, key_hash: u32, text: &str) -> bool {
        let (Some((ctx, f)), Ok(t)) = (self.from_table(screen::TEXT_OVERRIDE), CString::new(text)) else { return false };
        let f: extern "C" fn(*mut c_void, u32, *const i8) -> i32 = unsafe { std::mem::transmute(f) };
        self.succeeded("text_override", f(ctx, key_hash, t.as_ptr()))
    }
    pub fn restore_text(&self, key_hash: u32) {
        if let Some((ctx, f)) = self.from_table(screen::TEXT_CLEAR) {
            let f: extern "C" fn(*mut c_void, u32) -> i32 = unsafe { std::mem::transmute(f) };
            self.succeeded("text_clear", f(ctx, key_hash));
        }
    }
}

fn name_hash(s: &str) -> u64 {
    s.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3))
}

/// The 32-bit number the game gives to a name.
pub fn joaat(s: &str) -> u32 {
    let mut h = 0u32;
    for b in s.bytes() {
        h = h.wrapping_add(b.to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// The 64-bit number the game gives to the name of a model: the lower half of MurmurHash3 x64-128, seed 0.
pub fn mm3_64(s: &str) -> u64 {
    let d = s.to_ascii_lowercase().into_bytes();
    let (c1, c2) = (0x87C3_7B91_1142_53D5u64, 0x4CF5_AD43_2745_937Fu64);
    let (mut h1, mut h2) = (0u64, 0u64);
    let mix1 = |k: u64| k.wrapping_mul(c1).rotate_left(31).wrapping_mul(c2);
    let mix2 = |k: u64| k.wrapping_mul(c2).rotate_left(33).wrapping_mul(c1);
    let read_from = |b: &[u8]| b.iter().rev().fold(0u64, |v, b| v << 8 | *b as u64);
    let mut blocks = d.chunks_exact(16);
    for b in &mut blocks {
        h1 ^= mix1(read_from(&b[..8]));
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52DC_E729);
        h2 ^= mix2(read_from(&b[8..]));
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5AB5);
    }
    let rest = blocks.remainder();
    if rest.len() > 8 {
        h2 ^= mix2(read_from(&rest[8..]));
    }
    if !rest.is_empty() {
        h1 ^= mix1(read_from(&rest[..rest.len().min(8)]));
    }
    let end = |mut k: u64| {
        k = (k ^ k >> 33).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        k = (k ^ k >> 33).wrapping_mul(0xC4CE_B9FE_1A85_EC53);
        k ^ k >> 33
    };
    h1 ^= d.len() as u64;
    h2 ^= d.len() as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = end(h1);
    h2 = end(h2);
    h1.wrapping_add(h2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_match_the_game() {
        assert_eq!(mm3_64("loading_screen_01"), 0x4139_DEC4_67B6_636B);
        assert_eq!(mm3_64("banshee"), 0x4892_BE1F_9E76_DE37);
        assert_eq!(joaat("chassis"), 0xD418_625E);
        assert_eq!(joaat("player"), 0x6F07_83F5);
    }

    #[test]
    fn structs_have_the_size_vise_expects() {
        use std::mem::{offset_of, size_of};
        assert_eq!(size_of::<NativeCall>(), 16 + 32 * 8 + 4 * 8);
        assert_eq!(size_of::<UiTable>(), 776);
        assert_eq!(offset_of!(UiTable, f), 24);
        // The last function of the table the mod uses, counted in the header of VISE 0.9.8.
        assert_eq!(offset_of!(UiTable, f) + 8 * screen::PHONE_APP_DOT, 760);
        assert_eq!((size_of::<HomeScreen>(), offset_of!(HomeScreen, tile), offset_of!(HomeScreen, fills), offset_of!(HomeScreen, label)), (128, 24, 32, 64));
        assert_eq!(offset_of!(Host, invoke_native), 64);
        assert_eq!(size_of::<PluginInfo>(), 56);
    }
}
