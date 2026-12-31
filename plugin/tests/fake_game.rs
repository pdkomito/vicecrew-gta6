//! The whole mod in a fake game, which imitates what is hard in the real one: objects that appear later without saying
//! which they are, people born some frames after being asked for, money that arrives a few frames later, a save that
//! changes midway, and a dead handle that would bring everything down.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use vicecrew::bridge::*;
use vicecrew::cast::Who;
use vicecrew::crew::key_of;
use vicecrew::game::Mod;
use vicecrew::glass::Route;
use vicecrew::keys::Pad;
use vicecrew_core::atlas::{Pin, GROUNDS, NAMES, PINS};
use vicecrew_core::clutter::CLUTTER;
use vicecrew_core::lamps::LAMPS;
use vicecrew_core::data::*;
use vicecrew_core::gang::*;
use vicecrew_core::menu::{Act, Screen};
use vicecrew_core::places::PLACES;
use vicecrew_core::turf::{door, of_place};
use std::ffi::{c_void, CStr};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;

#[derive(Clone, Debug)]
struct Object {
    id: u64,
    model: u64,
    pos: V3,
    heading: f32,
    frozen: bool,
    interior: i32,
    /// Deleted, it can still be found for a few frames.
    vanishes_at: i32,
    /// In whose hand it is.
    held_by: Option<u64>,
    /// Was there before the mod.
    of_street: bool,
    /// The mod made it its own, which is what lets it take out a thing of the streets.
    taken: bool,
    /// The game takes some frames to know in which room is what was just moved.
    moved_at: i32,
}

/// A door of the game. Shut, it stands along its heading from the hinge, with a wall to the sides of the opening.
#[derive(Clone, Debug)]
struct Leaf {
    /// Its number, which is always the same, and the thing it is this time.
    number: u64,
    id: u64,
    pos: V3,
    heading: f32,
    width: f32,
    /// It only looks like a door: the wall goes on behind it.
    painted: bool,
    /// The frame in which its area is loaded: before that, the game forgets what it is told.
    here_at: Option<i32>,
    /// As the game makes it every time it loads the area, and as it is.
    was_locked: bool,
    locked: bool,
    /// The same for the ones the game holds in place: they do not move, locked or not.
    was_stuck: bool,
    stuck: bool,
    /// How open it is, how open it should be, and until when the game leaves it like that.
    open: f32,
    wants: f32,
    until: i32,
    /// Meters of wall to the sides of the opening, where it faces and behind it.
    walls: [f32; 2],
    /// Somebody told it something.
    touched: bool,
    /// The game has it wide open, until somebody tells it something.
    was_open: bool,
    stays_open: bool,
    /// The frame in which the game makes a door of it: before that, it is a thing like any other.
    real_at: i32,
}
impl Leaf {
    /// Along the leaf from the hinge, and out of it to the side it faces.
    fn seen_from(&self, p: V3) -> [f32; 2] {
        let (s, c) = self.heading.sin_cos();
        let (x, y) = (p[0] - self.pos[0], p[1] - self.pos[1]);
        [x * c + y * s, -x * s + y * c]
    }
    fn middle(&self) -> V3 {
        let (s, c) = self.heading.sin_cos();
        [self.pos[0] + c * self.width / 2.0, self.pos[1] + s * self.width / 2.0, self.pos[2] + 1.0]
    }
    fn is_here(&self, frame: i32) -> bool {
        self.here_at.is_some_and(|q| frame >= q)
    }
    /// What of it stops a line: the leaf, for who sees things, and the wall around it, for who sees the map.
    fn stops(&self, from: V3, to: V3, things: bool, map: bool) -> Option<(V3, V3, u64)> {
        let ([a0, o0], [a1, o1]) = (self.seen_from(from), self.seen_from(to));
        let side = if o0 >= 0.0 { 1.0f32 } else { -1.0 };
        let cross = |depth: f32| {
            let (near, far) = (o0 * side - depth, o1 * side - depth);
            let k = near / (near - far);
            (near > 0.0 && far <= 0.0).then(|| (a0 + (a1 - a0) * k, [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * k)))
        };
        let inside = |along: f32| (self.width.min(0.0)..=self.width.max(0.0)).contains(&along);
        let (s, c) = self.heading.sin_cos();
        let normal = [-s * side, c * side, 0.0];
        if !(-0.1..2.2).contains(&(from[2] - self.pos[2])) {
            return None;
        }
        let beside = |along: f32| if inside(along) { 0.0 } else { along.abs().min((along - self.width).abs()) };
        let wall = self.walls[(side < 0.0) as usize];
        let on_wall = cross(0.1).filter(|(along, _)| map && !inside(*along) && beside(*along) < wall);
        let on_leaf = cross(0.0).filter(|(along, _)| inside(*along) && (map && self.painted || things && self.open < 0.2));
        on_wall.map(|x| (x.1, normal, 0)).or(on_leaf.map(|x| (x.1, normal, if things { self.id } else { 0 })))
    }
}

/// Where a line gets into a box, and which way that side faces. From inside of it the game sees nothing.
fn gets_into(low: V3, high: V3, from: V3, to: V3) -> Option<(V3, V3, u64)> {
    let (mut enters, mut leaves, mut normal) = (f32::MIN, f32::MAX, [0.0; 3]);
    for i in 0..3 {
        let step = to[i] - from[i];
        if step.abs() < 1e-6 {
            if from[i] < low[i] || from[i] > high[i] {
                return None;
            }
            continue;
        }
        let (a, b) = ((low[i] - from[i]) / step, (high[i] - from[i]) / step);
        if a.min(b) > enters {
            enters = a.min(b);
            normal = [0.0; 3];
            normal[i] = -step.signum();
        }
        leaves = leaves.min(a.max(b));
    }
    (enters <= leaves && (0.0..=1.0).contains(&enters)).then(|| ([0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * enters), normal, 0))
}

/// Where a line meets a straight wall, and which way that faces.
fn stops_at([a, b]: [[f32; 2]; 2], from: V3, to: V3) -> Option<(V3, V3, u64)> {
    let (wall, line, away) = ([b[0] - a[0], b[1] - a[1]], [to[0] - from[0], to[1] - from[1]], [a[0] - from[0], a[1] - from[1]]);
    let cross = |u: [f32; 2], v: [f32; 2]| u[0] * v[1] - u[1] * v[0];
    let turn = cross(line, wall);
    if turn.abs() < 1e-6 {
        return None;
    }
    let (k, along) = (cross(away, wall) / turn, cross(away, line) / turn);
    let long = wall[0].hypot(wall[1]);
    let side = if turn > 0.0 { 1.0 } else { -1.0 };
    ((0.0..=1.0).contains(&k) && (0.0..=1.0).contains(&along))
        .then(|| ([0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * k), [-wall[1] / long * side, wall[0] / long * side, 0.0], 0))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Task {
    /// Nothing: whoever is in the group of the player goes after them.
    Still,
    /// Told to stand there.
    Stand,
    /// To this heading, and then nothing.
    Turn(f32),
    Walk(V3, f32),
    Gesture(u32),
    Fight(u64),
    Wander,
    /// On foot to this person or vehicle, around what is in the way; and in a straight line to a point.
    RunTo(u64, f32),
    Straight(V3, f32),
    /// To this seat of a vehicle, -1 being the wheel, and out of it.
    /// The vehicle, the seat, and whether they pull out whoever is on the way to it.
    Board(u64, i32, bool),
    Exit,
    /// Next to this person with the gun on them; and walking to a point with the gun on them.
    Cover(u64),
    CoverFrom(V3, u64),
    /// Away from the player, on their own.
    Flee,
}

/// A thing the map has at a place.
#[derive(Clone, Debug)]
struct Belonging {
    id: u64,
    model: u64,
    pos: V3,
    gone: bool,
}
/// The number of the first of them.
const BELONGINGS: u64 = 3_000_000;

#[derive(Clone, Debug)]
struct Person {
    id: u64,
    model: u64,
    pos: V3,
    heading: f32,
    health: i32,
    whole: i32,
    side: u32,
    /// Walks with the player.
    grouped: bool,
    /// In a gesture of the game: they do not move, whatever they are told, until it is over. `leaves` is set when the way out
    /// was asked for, and the frame is the one in which they are up.
    gesture: bool,
    leaves: bool,
    up_at: i32,
    /// The vehicle and the seat they are in, besides the wheel.
    seat: Option<(u64, i32)>,
    calm: bool,
    /// With the hands up in a robbery.
    surrendered: bool,
    /// After someone, and only aims for now.
    holds_fire: bool,
    /// After someone to arrest them; with the gun on someone; and fighting with the hands.
    arrests: bool,
    aims: bool,
    brawls: bool,
    /// Gets out of a vehicle to fight, as everyone does.
    leaves_car: bool,
    /// How far from who they cover.
    far: f32,
    /// Does not bump into the player.
    lets_by: bool,
    /// Asked for by the mod, and not of the streets.
    of_mod: bool,
    /// The frame in which the mod made someone of the streets its own: only in that one they can be taken out for good.
    marked: i32,
    /// Just made, and not shown yet.
    hidden: bool,
    guns: Vec<u32>,
    task: Task,
    interior: i32,
    /// The clothes and the face, drawn when they are born, and the frame from which the game knows which.
    outfit: u32,
    born: i32,
    /// What keeps someone of the gang on their feet in a fight: how many of the five settings they were given.
    tough: u32,
    /// Whose way of fighting they were given, and what was turned on and off after it.
    nature: u32,
    ways: std::collections::BTreeMap<i32, bool>,
    /// How many times they were told to fight.
    told: u32,
    /// What they said, by the name of the line, and in which frame.
    said: Vec<(i32, u32)>,
    /// The voice the mod gave them; the one of the street, which refuses the lines of a gang, is zero.
    voice: u32,
    /// The circle they defend, and the way the game's squads fight that they were given.
    ground: Option<(V3, f32)>,
    style: u32,
}
/// Clothes the mod asked the game to load: the number of the request, for whom, which, and when they are ready.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Clothes {
    id: u64,
    model: u64,
    outfit: u32,
    ready_at: i32,
}
/// One line of the list of what can be done with who the player faces.
#[derive(Clone, Debug)]
struct Choosable {
    id: i32,
    action: u32,
    text: u32,
    above: i32,
    /// On the screen: until then it is only being made.
    shows: bool,
    pressed: bool,
    script: i32,
    /// How long its key has to be held, in milliseconds, or 0 for a tap; for how long it is, in frames; and the ring closed.
    ring: i32,
    held: i32,
    filled: bool,
}
impl Person {
    /// The game says it only in the frames of a shot.
    fn shoots(&self, frame: i32) -> bool {
        matches!(self.task, Task::Fight(_)) && !self.holds_fire && self.health > 0 && frame % 7 < 2
    }
}

#[derive(Clone, Debug)]
struct Vehicle {
    id: u64,
    model: u64,
    pos: V3,
    health: i32,
    driver: Option<u64>,
    drives: bool,
    /// The vehicle its driver goes after.
    after: Option<u64>,
    /// 1 is an ordinary car.
    class: u32,
    /// 1 is open and 7 has to be broken into.
    lock: i32,
    /// Of the police, with the lights on.
    lights: bool,
    /// The police goes after whoever drives it, and it was ever the player's.
    stolen: bool,
    owned: bool,
    /// Its physics woke up: until then it stays where it was made, even in the air.
    awake: bool,
}

#[derive(Clone, Debug)]
struct PromptDot {
    id: i32,
    pos: V3,
    /// Over the head of this person.
    on: Option<u64>,
    text: String,
    complete: bool,
}

/// A map icon: only the script that placed it removes it.
#[derive(Clone, Debug, PartialEq)]
struct Icon {
    id: i32,
    style: u32,
    pos: V3,
    name: u32,
    script: i32,
    /// The modifier of the game on it, if there is any.
    modifier: u32,
}
/// The icon the game has for one of its own places.
#[derive(Clone, Debug, PartialEq)]
struct Official {
    /// None while it is not on the map.
    number: Option<i32>,
    figure: u32,
    wears: Vec<u32>,
    /// The frame in which it goes away or comes back.
    due: i32,
    times: i32,
}
/// What the game has on its own icons, near them.
const OF_THE_STORY: u32 = 0x239E_F6D6;
/// Where the memory of the game with the icons is: the start, the state of each one, the icons, where each one is, what says
/// if it is of a ground, and the modifiers.
const RESERVE: u64 = 0x2_0000_0000;
const STATES: usize = 0x100;
const BLIPS: usize = 0x1000;
const SPOTS: usize = 0x8000;
const KINDS: usize = 0xA000;
const LISTS: usize = 0xB000;
const RESERVE_END: usize = 0xE000;
const ROOM: usize = 48;
const MAP_FIGURE: u32 = 0x4D53_5052;
/// The crown on the plate of the gangs.
const GANG_FIGURE: u32 = 0x4D53_5054;
const MAP_STYLE: u32 = 0x4D53_5400;
/// The style of an icon of the game with the color of the gang.
const TURF_STYLE: u32 = 0x3000_0000;
/// The crown, on a plate of any color.
fn is_crown(style: u32) -> bool {
    (MAP_STYLE + 1..=MAP_STYLE + 0xFF_FFFF).contains(&style)
}
/// The numbers of the free texts start here.
const FREE_TEXT: u32 = 0x7E57_0000;
/// The styles of the game the mod uses besides its own: friend and goal.
const GAME_STYLES: [&str; 2] = ["blip_style_companion", "blip_style_objective"];
/// What the player holds to face someone, the two keys of the options, and what the first of them also does.
const LOCK_ON: u32 = 0xF898_2F00;
const OPTION_KEYS: [u32; 2] = [0x760A_9C6F, 0x8454_3902];
/// The keys of the lines of a door: a tap and two that are held. What else is on the last one: DROP_WEAPON,
/// SELECT_RADAR_MODE and REVEAL_HUD.
const LINE_KEYS: [u32; 3] = [0xD51B_784F, 0xE3BF_959B, 0x8454_3902];
const ON_THE_LAST: [u32; 3] = [0x7DBC_D016, 0x0F39_B3D4, 0xCF8A_4ECA];
/// The two people the player can be.
const JASON: u32 = 0x1A5_0001;
const LUCIA: u32 = 0x1A5_0002;
const DROP_WEAPON: u32 = 0x7DBC_D016;
const PHONE_KEY: u32 = 0x4CF8_71D0;
/// The key of the prompts, for who asks if it is still down.
const PROMPT_KEY: u32 = 0x4689_11EE;
/// The model of a door comes from its number; a keypad has its body this far above its origin.
const DOOR_MODEL: u64 = 0xD00D_0000;
const KEYPAD_BODY: f32 = 1.188;
const BARE_HANDS: u32 = 0x5595_784F;
fn keypad() -> u64 {
    mm3_64("prop_am_keypad_01a")
}
/// The rooms of the interiors, as the game calls them.
fn room_key(interior: i32) -> u32 {
    if interior == 0 { 0 } else { 0xEA00_0000 + interior as u32 }
}
/// The names of who the game does not know.
const STRANGER: [u32; 5] = [0x3F88_CBCE, 0xB849_CC12, 0x5524_A1B5, 0x24E4_B541, 0x9B16_BF27];
/// The ways the game has of saying who the player faces.
const FACED: u64 = 0x3CD0_DB1E_C11E_0857;
const TARGETED: u64 = 0x6637_598F_5199_C222;
/// The gestures that lean on something, sit on it or cross the legs: on nothing, in the middle of the street, they show.
const LEANING: [u32; 5] = [0xA139_7A50, 0xDA9A_5D5D, 0xE1D3_99AD, 0xF4BC_F4D1, 0xD59F_2AF0];
/// Farther than this, who is told to go "by any means" takes a vehicle of the street.
const ON_FOOT: f32 = 25.0;
/// The dot of the objective in red, for the enemies, and in the color of each job.
const ENEMY_STYLE: u32 = 0x4D52_0001;
const JOB_STYLE: u32 = 0x4D52_0100;
fn style_of(job: Job) -> u32 {
    JOB_STYLE + job as u32
}
fn is_job(style: u32) -> bool {
    Job::ALL.iter().any(|j| style_of(*j) == style)
}

/// The default order of the game's drawings, and the mod's, above everything on the screen.
const DEFAULT_ORDER: i32 = 4;
const SCREEN_ORDER: i32 = 5;
/// The screen the game makes for the phone and repaints every frame, and the number of the one it gives to the mod.
const GAME_SCREEN: i32 = 35;
const MOD_SCREEN: i32 = 32767;

/// The phone in the player's hand.
#[derive(Clone, Debug)]
struct Phone {
    id: u64,
    pos: V3,
    /// The screen it shows.
    screen: i32,
    vanishes_at: i32,
}

/// The screen the mod asked the game for.
#[derive(Clone, Debug, Default)]
struct Panel {
    /// Frames drawn on it, and the images it shows.
    draws: u32,
    shows: Vec<u64>,
    /// The last frame in which the mod drew on it, and in which it was on a phone.
    painted_at: i32,
    seen_at: i32,
}

/// How the game behaves with the phone: what the mod does not know before running in it.
#[derive(Clone, Debug)]
struct Style {
    /// The phone does not exist as an object.
    no_object: bool,
    /// Which phone it is.
    model: u64,
    /// Which way of putting it away works, from 1 to 4; 0 is none.
    lowers: u8,
    /// Back reaches the phone despite the lock.
    lock_leaks: bool,
    /// Which question gives the phone, from 0 to 3.
    lookup: usize,
    /// The other questions give something else the player is holding.
    other_thing: bool,
    /// Frames until the phone reaches the hand.
    arrives: i32,
    /// The number of the screen the game gives to the mod.
    screen: i32,
    /// The phone moves its highlight even with the arrows of the menu disabled.
    arrows_leak: bool,
    /// Which of the game's families of actions answer to a pad: 1 its menus, 2 its scripts, 4 its front end.
    families: u8,
}

/// Each button of the pad in the three families of the game's actions: menus, scripts and front end.
const PAD_ACTIONS: [(u16, [u32; 3]); 10] = [
    (0x1000, [0x43DB_F61F, 0x3793_3367, 0xC7B5_340A]),
    (0x2000, [0x3085_88E6, 0x22A3_B800, 0x156F_7119]),
    (0x4000, [0xFBD7_B3E6, 0xA4DB_0458, 0x6DB8_C62F]),
    (0x8000, [0xD596_CFB0, 0x771D_6E13, 0x7C01_62C0]),
    (0x0100, [0xCBD5_B26E, 0xE624_C062, 0xE885_EF16]),
    (0x0200, [0x110A_D1D2, 0x91E9_231C, 0x17BE_C168]),
    (0x0001, [0x911C_B09E, 0x0DC1_5ADD, 0x6319_DB71]),
    (0x0002, [0x4403_F97F, 0xB1DA_5574, 0x05CA_7C52]),
    (0x0004, [0xAD7F_CC5B, 0x1AF8_1D9E, 0xA65E_BAB4]),
    (0x0008, [0x65F9_EC5B, 0x82A9_B758, 0xDEB3_4313]),
];

/// An interior: number, name, center and meters to the wall.
type Room = (i32, u64, V3, f32);

struct Game {
    frame: i32,
    manner: Style,
    hand: Option<Phone>,
    /// Since when the phone is open, and until when no question finds it.
    opened_since: Option<i32>,
    hidden_until: i32,
    rooms: Vec<Room>,
    /// Each of the calls that can be heavy, with its frame; zero is a memory read.
    heavy_calls: Vec<(i32, u64)>,
    /// A function that takes this many milliseconds.
    sluggish: Option<(u64, u64)>,
    order: i32,
    /// Straight drawings, in this frame and in the one before: zero, what is seen in the image, and the place.
    draws: Vec<(i32, u64, [f32; 4])>,
    draws_before: Vec<(i32, u64, [f32; 4])>,
    /// Where the drawings go, the mod's screen and what was drawn on it in this frame.
    target: i32,
    panel: Option<Panel>,
    in_panel: Vec<(u64, [f32; 4])>,
    /// How many times the mod put its screen on a phone.
    placed: usize,
    deliveries: usize,
    worst_deliveries: usize,
    all_deliveries: usize,
    /// Images of other mods, which count toward the limit of 64.
    other_images: usize,
    back_on_pad: i32,
    taps: Vec<(u8, bool)>,
    /// The key the game takes as Back, and when the phone handles each press: a few frames after the mod sees it.
    back_key: u8,
    before: [bool; 2],
    back_at: Vec<i32>,
    open_at: Vec<i32>,
    in_front: bool,
    texts: HashMap<u32, String>,
    overridden: HashMap<u32, String>,
    /// The places without the icon of the game's own.
    hidden: HashSet<u32>,
    /// The places the player already knows, and the icons of them.
    explored: HashSet<usize>,
    /// In order, so that the same seed always makes the same mess.
    official: BTreeMap<usize, Official>,
    /// The places whose icon is in the space that was of another one's.
    moved: HashMap<usize, usize>,
    /// The figures of the game that give way to another.
    swaps: HashMap<u32, u32>,
    /// The functions of the game with one of the mod in front of them.
    hooks: HashMap<u64, usize>,
    held_back: HashMap<u32, u32>,
    /// VISE no longer lets us call the game.
    leaving: bool,
    player: Option<V3>,
    heading: f32,
    interior: i32,
    minutes: i64,
    objects: Vec<Object>,
    /// Frame in which it appears, model and place.
    incoming: Vec<(i32, u64, V3)>,
    next: u64,
    erased_count: Vec<u64>,
    /// Models this version of the game does not have.
    lacks: Vec<u64>,
    people: Vec<Person>,
    /// The places around that can be robbed: number, kind and state.
    sites: Vec<[u32; 3]>,
    vehicles: Vec<Vehicle>,
    doors: Vec<Leaf>,
    /// What stopped the last line that was looked along, and how many were looked along in this frame, and at most in one.
    stopped_by: Option<(V3, V3, u64)>,
    lines: [usize; 2],
    /// The camera of the mod, and whether the screen shows it; and the body of the player is not drawn.
    camera: Option<(i32, bool)>,
    no_body: bool,
    /// The gun in the hand of the player, which the numbers of the keyboard change; and who has them in their arms.
    in_hand_now: u32,
    numbers: u16,
    held_by: Option<u64>,
    /// The key of the prompts is down, and the one of a line that is held. The rings say nothing.
    prompt_down: bool,
    holds: Option<u32>,
    silent_rings: bool,
    /// Who the player is now, the shots of the stun gun, and until when the player is down with one.
    character: u32,
    shocks: Vec<(V3, V3)>,
    stunned_until: i32,
    /// Frame in which they are born, model, place and heading; `true` for a vehicle.
    births: Vec<(i32, u64, V3, f32, bool)>,
    birth_lag: i32,
    /// The group people come into the game with.
    birth_side: u32,
    refuse_people: bool,
    vehicles_made: usize,
    models: HashMap<u64, i32>,
    around: Vec<u64>,
    player_health: i32,
    player_car: Option<u64>,
    aimed: Option<u64>,
    /// The button to aim is down; who the player faces, and which question of the game tells it (0: none does).
    aims: bool,
    faced: Option<u64>,
    faced_by: u64,
    options: Vec<Choosable>,
    /// The game takes the options away by itself.
    drops_options: bool,
    /// Nobody finds the way around what is in front of them.
    no_way: bool,
    /// Where every vehicle is heading, in radians, and the ones against a wall: 1 on the right side and -1 on the left.
    car_turn: f32,
    leaning: Vec<(u64, f32)>,
    clothes: Vec<Clothes>,
    outfits_made: u32,
    player_shoots: bool,
    player_guns: Vec<u32>,
    no_room_for_guns: bool,
    /// How much each shot second takes from the health of theirs and of ours.
    damage: [i32; 2],
    /// There is no free floor anywhere.
    no_floor: bool,
    /// Lines that no voice has.
    mute: Vec<u32>,
    /// The player holds the button to give up.
    gives_up: bool,
    /// How many times the game was asked for a free spot of floor: each one takes it 4 to 8 ms.
    asked_floor: usize,
    /// Floors and tables: from and to in Y, and the height of the top.
    solids: Vec<(f32, f32, f32)>,
    /// Every yard is closed: nobody drives anywhere.
    gates: bool,
    /// Walls standing in the street: where, and how wide around.
    walls: Vec<(V3, f32)>,
    /// Walls of the map, straight on it from one point to the other.
    faces: Vec<[[f32; 2]; 2]>,
    /// Boxes in the way, from one corner to the other, and what a ray that sees them is told: the map, a vehicle or a thing.
    boxes: Vec<(V3, V3, u64)>,
    /// The interior of a place: its middle, how far it goes and its number this time. And what the game has in it, with the
    /// sets that are on and the rules about what is hidden.
    home: Option<(V3, f32, i32)>,
    belongings: Vec<Belonging>,
    /// The groups of lights in the memory of the game, with the state of each.
    lamps: BTreeMap<u32, u32>,
    sets: BTreeMap<u32, bool>,
    rules: Vec<(u64, V3, f32)>,
    /// Where the camera looks, when that is not where the player does.
    gaze: Option<f32>,
    tilt: f32,
    /// Where the mod turned it to, at each frame.
    gazes: Vec<f32>,
    look: bool,
    /// The things nobody finds anything in.
    emptied: Vec<u64>,
    /// Where there is asphalt, and how wide.
    roads: Vec<(V3, f32)>,
    /// Nobody leaves a gesture by the way out of the game: only when it is cut.
    long_gestures: bool,
    /// The frames in which the game waited for the answer about a pad that does not exist.
    no_pad: Vec<i32>,
    /// The player has no group yet, how far from them one can join it, and whether it takes anybody anywhere.
    no_group: bool,
    /// The game takes the player as the leader of no group, as it once did after a fight.
    no_leader: bool,
    /// The places whose icon the game itself took off the map.
    off_the_map: Vec<usize>,
    /// The game says no to a color on its own icons, and how many times it did.
    no_colors: bool,
    refused: i32,
    group_reach: f32,
    /// The police is after the player, and how many times it was called off.
    wanted: bool,
    called_off: usize,
    group_walks: bool,
    /// For how many frames the player is in a vehicle: after a second, whoever is in the group and next to it gets in too.
    sat: i32,
    mission: bool,
    objectives: Vec<(u32, String)>,
    subtitles: Vec<String>,
    /// The destination on the map and whether the mod set it, and the ways of setting it that work: to an icon, to a point.
    destination: Option<(V3, bool)>,
    takes_destination: [bool; 2],
    /// The pictures of the game someone holds, and since when; and the ones drawn in this frame and in the one before.
    pictures: HashMap<u64, i32>,
    other_pictures: usize,
    drawn: Vec<(u64, [f32; 4])>,
    drawn_before: Vec<(u64, [f32; 4])>,
    contacts: HashMap<u32, (String, String)>,
    no_contacts: bool,
    messages: Vec<(String, bool)>,
    answers: Vec<String>,
    chosen: Option<usize>,
    rings: Vec<(String, String)>,
    wallet: i64,
    bank: i64,
    /// BuckMe debits the game has not posted yet, and the inventory that does not answer.
    debits: Vec<(i32, i64)>,
    no_buckme: bool,
    bills: Vec<(i32, i64)>,
    refuse_bill: bool,
    refuse_objects: bool,
    /// Frames between the request and the object appearing.
    lag: i32,
    dots: Vec<PromptDot>,
    icons: Vec<Icon>,
    /// Figures and styles given to the map, and how many deliveries it still refuses.
    on_map: [usize; 3],
    map_refuses: usize,
    /// Size and the last frame in which it was drawn.
    images: HashMap<u64, (usize, usize, i32)>,
    /// A number made from the pixels of each image: the same place gets another one, and what counts is what is seen.
    contents: HashMap<u64, u64>,
    worst_loose: usize,
    saves: HashMap<String, Vec<u8>>,
    /// A name whose reading failed at this load: the game says nothing about it.
    failed_name: &'static str,
    generation: u64,
    present: i32,
    phone: bool,
    launched: bool,
    app: u32,
    /// The icon the phone highlights, which one VISE thinks it is (0 when it forgot), and whether Accept works on it.
    highlight: u32,
    known: u32,
    selectable: bool,
    /// VISE took the end of the old home screen for the one of the new: for it the phone is closed, until it really is.
    lost: bool,
    /// VISE says one frame later where the highlight went, and what it said in the frame before.
    says_late: bool,
    known_before: u32,
    /// With more apps than places the home screen has two pages, and ViceCrew is alone on the second. The one that shows, and
    /// when VISE says where the highlight went after the page turned.
    pages: u32,
    page: u32,
    known_at: i32,
    /// How many times the mod pressed the button of the phone for the player.
    phone_asked: usize,
    /// How many times the phone filled its home screen, and the game's apps opened from it.
    fills: u64,
    others_opened: usize,
    /// Actions disabled in this frame, and the arrows of the frame before.
    off: Vec<u32>,
    arrows: [bool; 4],
    /// Actions that have their key alone in this frame. The key of Back also crouches, and the game hears it two frames late.
    alone: Vec<u32>,
    heard: [bool; 3],
    crouching: bool,
    crouches: usize,
    point: bool,
    about: i32,
    locks: HashMap<u32, i32>,
    events: Vec<(String, String)>,
    log_text: Vec<String>,
    disabled: usize,
    errors: Vec<String>,
}

thread_local! {
    static GAME: Cell<*mut Game> = const { Cell::new(std::ptr::null_mut()) };
    static KEYS: RefCell<[bool; 256]> = const { RefCell::new([false; 256]) };
    static BUTTONS: Cell<Option<u16>> = const { Cell::new(None) };
    /// The buttons of a pad that only the game reads, such as a DualSense: XInput knows nothing about it.
    static GAME_PAD: Cell<u16> = const { Cell::new(0) };
    static MEMORY: RefCell<HashMap<u64, Vec<u8>>> = RefCell::new(HashMap::new());
    static TOLD: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

const BASE: u64 = 0x7FF6_0000_0000;

/// What a thread that is not the game's sees: the memory, whether there is a pad, and whether it has to wait. Only one test
/// at a time uses it.
static APART: Mutex<Option<HashMap<u64, Vec<u8>>>> = Mutex::new(None);
static PAD_APART: AtomicBool = AtomicBool::new(false);
static WAIT_APART: AtomicBool = AtomicBool::new(false);
static ONE_APART: Mutex<()> = Mutex::new(());

fn on_game_thread() -> bool {
    !GAME.get().is_null()
}
fn wait_apart() {
    while WAIT_APART.load(SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}
fn find(m: &HashMap<u64, Vec<u8>>, pos: u64, to: &mut [u8]) -> bool {
    m.iter().any(|(o, d)| {
        let fits = pos >= *o && pos + to.len() as u64 <= o + d.len() as u64;
        if fits {
            to.copy_from_slice(&d[(pos - o) as usize..][..to.len()]);
        }
        fits
    })
}

fn v3(a: u64, b: u64) -> V3 {
    [f32::from_bits(a as u32), f32::from_bits((a >> 32) as u32), f32::from_bits(b as u32)]
}
fn pack_v3(v: V3) -> (u64, u64) {
    (v[0].to_bits() as u64 | (v[1].to_bits() as u64) << 32, v[2].to_bits() as u64)
}
fn distance(a: V3, b: V3) -> f32 {
    vicecrew::prompts::distance(a, b)
}
fn text(p: *const i8) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("NOT UTF-8").to_string() }
}
const PLAYER: u64 = 1;
/// What the player is holding that is not the phone.
const CUP: u64 = 4242;
const FLOOR: u64 = 0x9CE6_1954_D5D6_3565;
const EXISTS: u64 = 0xF848_F103_C6D3_7271;
const FIND: u64 = 0xB6C9_BC96_1EBC_05DD;
const CREATE: u64 = 0x5649_5345_4352_4F31;
const INTERIOR_AT: u64 = 0xA3B9_6F8F_322C_9361;
const PHONE_MODEL: u64 = 0x27FF_07A6_69B1_98F4;
/// The furniture: the shelf of products, a drum of material, the table and the box of first aid.
const SHELF: &str = "prop_am_storage_shelf_03b";
const DRUM: &str = "prop_am_barrel_plastic_02a";
const TABLE: &str = "prop_am_table_metal_01a";
const FIRST_AID: &str = "prop_am_con_firstaid_03a";
const OPEN: u32 = 0xE15D_E0A1;
const LEAVE: u32 = 0xDE4D_21CB;
const REMINDERS: u32 = 0x42AB_4B87;
/// ViceCrew's icon on the phone's home screen, and the one above it: an app the game does not let open.
const APP: u32 = 77;
const FADED: u32 = 0x5E18_DE2B;
/// The home screen: ViceCrew is the third icon of the last row, and the others are any apps of the game.
const ICONS: i32 = 16;
const OTHER: u32 = 0x1000;
fn icon_at(slot: i32) -> u32 {
    match slot { 14 => APP, 10 => FADED, _ => OTHER + slot as u32 }
}
fn slot_of(icon: u32) -> i32 {
    match icon { APP => 14, FADED => 10, _ => (icon - OTHER) as i32 }
}
/// Two of the texts that tell which language the game is in.
const SHOWER: u32 = 0x5181_EBCA;
const GAME_WORD: u32 = 0xA08A_BCF1;
/// The groups of the player and of the guards of a place.
const PLAYER_SIDE: u32 = 0x6F07_83F5;
const GUARD_SIDE: u32 = 3_093_063_478;
/// Money of the game, in the drawers and on the counters.
const MONEY: [u64; 4] = [0x4AC0_C875_D0CA_22B7, 0x7B6F_EE9F_CA26_241B, 0x1260_7DC6_63AB_A62B, 0xA58F_01EE_DEA1_15E1];
const PLAYER_GROUP: u64 = 7;
/// Seats of any vehicle, besides the wheel.
const SEATS: i32 = 3;
/// Frames the end of a gesture takes.
const RISING: i32 = 20;

/// Every picture of the game the mod can ask for.
fn has_picture(key: u64) -> bool {
    let of_things = [MATERIAL_ART, VEST_ART, MEDKIT_ART].into_iter();
    of_things.chain(FACTIONS.iter().map(|x| x.art)).chain(WEAPONS.iter().map(|x| x.art)).chain(RIDES.iter().map(|x| x.art)).chain(GOODS.iter().map(|x| x.art)).any(|a| mm3_64(a.name) == key)
}

impl Game {
    fn object(&mut self, id: u64, usage: &str) -> Option<&mut Object> {
        if self.erased_count.contains(&id) {
            self.errors.push(format!("{usage} with a deleted object: the game would crash"));
        }
        self.objects.iter_mut().find(|o| o.id == id)
    }

    fn phone(&mut self, id: u64, usage: &str) -> Option<&mut Phone> {
        if self.hand.as_ref().is_none_or(|m| m.id != id) {
            self.errors.push(format!("{usage} with a phone that does not exist: the game would crash"));
        }
        self.hand.as_mut()
    }

    /// What each of the game's four questions gives: what the player is holding.
    fn in_hand(&self, lookup: usize) -> u64 {
        match &self.hand {
            Some(m) if lookup == self.manner.lookup && self.frame >= self.hidden_until => m.id,
            _ => if self.manner.other_thing { CUP } else { 0 },
        }
    }

    /// The interior of a place: the one of the room that covers it, or the player's, if the player is there.
    fn interior_at(&self, v: V3) -> i32 {
        let covers = |c: &&Room| (v[0] - c.2[0]).hypot(v[1] - c.2[1]) < c.3 && (v[2] - c.2[2]).abs() < 3.0;
        let from_here = self.player.is_some_and(|p| distance(p, v) < 11.0);
        if let Some((_, _, home)) = self.home.filter(|x| distance(x.0, v) < x.1) {
            return home;
        }
        match self.rooms.iter().find(covers) {
            // The garage, once loaded again, has another number.
            Some((555, ..)) if self.interior == 556 => 556,
            Some(c) => c.0,
            None if from_here && !self.rooms.iter().any(|c| c.0 == self.interior) => self.interior,
            None => 0,
        }
    }

    /// A keypad is in the room its origin is in, and under the floor there is none.
    fn interior_of_thing(&self, at: V3) -> i32 {
        let near = |d: &&Leaf| distance(d.pos, [at[0], at[1], d.pos[2]]) < 3.0;
        if self.doors.iter().find(near).is_some_and(|d| at[2] < d.pos[2]) { 0 } else { self.interior_at(at) }
    }
    fn door(&mut self, number: u64, usage: &str) -> Option<&mut Leaf> {
        if !self.doors.iter().any(|d| d.number == number) {
            self.errors.push(format!("{usage} of a door that does not exist: {number:X}"));
        }
        let q = self.frame;
        self.doors.iter_mut().find(|d| d.number == number && d.is_here(q))
    }

    fn lock(&self, keypress: u32) -> bool {
        self.locks.get(&keypress).is_some_and(|n| *n > 0) && !self.manner.lock_leaks
    }

    /// The home screen opens with the highlight on an icon.
    fn open_phone(&mut self, icon: u32) {
        self.phone = true;
        self.fills += 1;
        self.page = (self.pages > 1 && icon == APP) as u32;
        self.move_to(icon);
    }
    /// The icons of the page that shows.
    fn icons_here(&self) -> i32 {
        if self.page > 0 { 1 } else { ICONS }
    }
    fn icon(&self, slot: i32) -> u32 {
        match (self.pages > 1, self.page) { (true, 1) => APP, (true, _) if slot == 14 => OTHER + 14, _ => icon_at(slot) }
    }
    fn slot(&self, icon: u32) -> i32 {
        if self.pages > 1 && icon == APP { 0 } else { slot_of(icon) }
    }
    /// Down past the last row, or up from the first: VISE shows the other page, and takes a little to say where the highlight is.
    fn turn_page(&mut self, down: bool) {
        self.page = down as u32;
        self.move_to(self.icon(if down { 0 } else { ICONS - 4 }));
        (self.known, self.known_at) = (0, self.frame + 5);
    }
    /// The player opens it: the highlight is on the first icon, and VISE only knows it from the first arrow on.
    fn open_phone_anew(&mut self) {
        self.open_phone(icon_at(0));
        self.known = 0;
    }
    /// The highlight goes to another icon, and VISE hears about it.
    fn move_to(&mut self, icon: u32) {
        (self.highlight, self.known, self.selectable) = (icon, icon, icon != FADED);
    }
    /// The game's actions that are down now, by the pad and by the keyboard, which reaches the game as if it were one: for it
    /// Q is RB, E is the right of the D-pad and Esc is B.
    fn controls_down(&self) -> Vec<u32> {
        let mut bits = GAME_PAD.get() | BUTTONS.get().unwrap_or(0);
        for (key, bit) in [(0x51, 0x0200), (0x45, 0x0008), (0x1B, 0x2000), (ENTER, 0x1000), (self.back_key, 0x2000)] {
            bits |= if KEYS.with_borrow(|k| k[key as usize]) { bit } else { 0 };
        }
        let mut v = if self.aims { vec![LOCK_ON] } else { vec![] };
        v.extend(self.prompt_down.then_some(PROMPT_KEY));
        v.extend(self.holds);
        for (bit, actions) in PAD_ACTIONS {
            for (i, action) in actions.into_iter().enumerate() {
                if bits & bit != 0 && self.manner.families & 1 << i != 0 {
                    v.push(action);
                }
            }
        }
        v
    }

    /// Accept on the home screen: the lock takes it first; then VISE, if it knows the icon; what is left is the game's.
    fn phone_accept(&mut self) {
        if !self.phone || !self.selectable {
            return;
        }
        if self.lock(OPEN) {
            *self.held_back.entry(OPEN).or_default() += 1;
        } else if self.known == APP && !self.lost {
            self.launched = true;
        } else if self.highlight != APP {
            self.others_opened += 1;
        }
    }

    /// Back reached the phone's home screen.
    fn phone_back(&mut self) {
        if !self.phone {
            return;
        }
        if self.lock(LEAVE) {
            *self.held_back.entry(LEAVE).or_default() += 1;
        } else {
            self.phone = false;
        }
    }

    fn native(&mut self, h: u64, c: &mut NativeCall) -> i32 {
        if self.leaving {
            self.errors.push(format!("called {h:016X} with VISE leaving"));
            return 7;
        }
        let a = c.args;
        let n = c.how_many;
        if [FLOOR, EXISTS, CREATE, INTERIOR_AT].contains(&h) || h == FIND && a[5] == 1 {
            self.heavy_calls.push((self.frame, h));
        }
        if let Some((_, ms)) = self.sluggish.filter(|l| l.0 == h) {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
        let mut pending = |count_of: u32| {
            if n != count_of {
                self.errors.push(format!("{h:016X} with {n} cells, and it takes {count_of}"));
            }
        };
        let r = &mut c.ret_vals;
        match h {
            0x030E_FF3E_8820_56A7 => r[0] = self.frame as u32 as u64,
            0x6471_F11F_F69D_8A77 => r[0] = if self.player.is_some() { PLAYER } else { 0 },
            0x6C66_0BB2_5792_A0F9 => {
                pending(3);
                let v = if a[0] == PLAYER || a[0] == CUP {
                    self.player.unwrap_or_default()
                } else if self.hand.as_ref().is_some_and(|m| m.id == a[0]) {
                    self.hand.as_ref().unwrap().pos
                } else if let Some(v) = self.vehicles.iter().find(|v| v.id == a[0]) {
                    v.pos
                } else if let Some(d) = self.doors.iter().find(|d| d.id == a[0]) {
                    d.pos
                } else if let Some(b) = self.belongings.iter().find(|b| b.id == a[0]) {
                    b.pos
                } else if a[0] >= PEOPLE {
                    self.person(a[0], "position").map(|o| o.pos).unwrap_or_default()
                } else {
                    self.object(a[0], "position").map(|o| o.pos).unwrap_or_default()
                };
                (r[0], r[1]) = pack_v3(v);
            }
            0xA7D6_A859_FDAD_2D4A => {
                if a[0] != 2 {
                    self.errors.push("the turn of the camera in another order".into());
                }
                let turn = self.gaze.unwrap_or(self.heading);
                r[0] = self.tilt.to_bits() as u64;
                r[1] = turn.to_bits() as u64;
            }
            0x19A2_2EB7_9460_2C16 => {
                let [turn, up] = [a[0], a[1]].map(|x| f32::from_bits(x as u32));
                if !(turn.abs() <= 3.15 && up.abs() < 1.0) {
                    self.errors.push(format!("the camera to {turn}, {up}"));
                }
                (self.gaze, self.tilt) = (Some(self.heading + turn), up);
                self.gazes.push(self.heading + turn);
            }
            0x91D0_AAF8_3DCF_226A => {
                let v = if a[0] == PLAYER {
                    self.heading
                } else if let Some(d) = self.doors.iter().find(|d| d.id == a[0]) {
                    d.heading + d.open * 1.5
                } else if self.vehicles.iter().any(|v| v.id == a[0]) {
                    self.car_turn
                } else {
                    self.person(a[0], "heading").map_or(0.0, |o| o.heading)
                };
                r[0] = v.to_bits() as u64;
            }
            0xBA3B_9AE4_30D4_63F9 => {
                pending(3);
                if self.vehicles.iter().any(|v| v.id == a[0]) {
                } else if a[0] >= PEOPLE {
                    if let Some(o) = self.person(a[0], "rotation") {
                        o.heading = f32::from_bits(a[2] as u32);
                    }
                } else if let Some(o) = self.object(a[0], "rotation") {
                    o.heading = f32::from_bits(a[2] as u32);
                }
            }
            0x53E2_5C7A_DC65_CCAE => {
                pending(8);
                if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == a[0]) {
                    v.pos = v3(a[2], a[3]);
                    let (driver, pos) = (v.driver, v.pos);
                    if driver == Some(PLAYER) {
                        self.errors.push("moved the vehicle of the player".into());
                    }
                    if let Some(x) = driver.and_then(|d| self.people.iter_mut().find(|x| x.id == d)) {
                        x.pos = pos;
                    }
                } else if a[0] >= PEOPLE {
                    let to = v3(a[2], a[3]);
                    let from = self.person(a[0], "move").map_or(to, |x| x.pos);
                    if self.in_view(from) || self.in_view(to) {
                        self.errors.push(format!("moved someone in front of the player, from {from:?} to {to:?}"));
                    }
                    if let Some(o) = self.person(a[0], "move") {
                        o.pos = to;
                    }
                } else {
                    let to = v3(a[2], a[3]);
                    let (inside, q) = (self.interior_of_thing(to), self.frame);
                    if let Some(o) = self.object(a[0], "move") {
                        (o.pos, o.moved_at) = (to, q);
                        if o.model == keypad() {
                            o.interior = inside;
                        }
                    }
                }
            }
            0x294E_68AB_8261_0485 => {
                pending(3);
                if let Some(o) = self.object(a[0], "freeze") {
                    o.frozen = a[2] == 1;
                }
            }
            0x7001_6772_9430_A0C2 => {
                pending(3);
                if self.object(a[0], "nothing in it").is_some() && a[2] == 1 {
                    self.emptied.push(a[0]);
                }
            }
            0xA89B_909E_4BE8_9767 => {
                pending(2);
                r[0] = if a[0] == PLAYER {
                    self.interior
                } else if a[0] >= PEOPLE {
                    self.person(a[0], "interior").map_or(0, |o| o.interior)
                } else {
                    self.object(a[0], "interior").map_or(0, |o| o.interior)
                } as u32 as u64;
            }
            0x14AD_5039_F891_B91F => {
                pending(2);
                let q = self.frame;
                r[0] = room_key(if a[0] == PLAYER { self.interior } else { self.object(a[0], "room").filter(|o| q >= o.moved_at + 6).map_or(0, |o| o.interior) }) as u64;
            }
            0x58EB_2497_FA5F_EFF1 | 0x4B9A_8E71_9260_63E3 | 0x562E_4C2A_72A2_0A2F | 0xECDA_45FE_2912_BC38 => {
                let lookup = [0x58EB_2497_FA5F_EFF1, 0x4B9A_8E71_9260_63E3, 0x562E_4C2A_72A2_0A2F, 0xECDA_45FE_2912_BC38].iter().position(|x| *x == h).unwrap();
                pending(if lookup == 0 { 3 } else { 2 });
                if a[0] != PLAYER || lookup == 0 && a[2] != 0 {
                    self.errors.push("what is in someone else's hand".into());
                }
                r[0] = self.in_hand(lookup);
            }
            0x6DEF_2C9A_2589_560C => {
                pending(2);
                let model = self.manner.model;
                r[0] = if a[0] == CUP {
                    0xC0B0
                } else if a[0] == PLAYER {
                    0x1A50
                } else if let Some(v) = self.vehicles.iter().find(|v| v.id == a[0]) {
                    v.model
                } else if let Some(d) = self.doors.iter().find(|d| d.id == a[0]) {
                    DOOR_MODEL + d.number
                } else if let Some(b) = self.belongings.iter().find(|b| b.id == a[0]) {
                    b.model
                } else if a[0] >= PEOPLE {
                    self.person(a[0], "model").map_or(0, |o| o.model)
                } else {
                    self.phone(a[0], "model").map_or(0, |_| model)
                };
            }
            INTERIOR_AT => {
                pending(2);
                r[0] = self.interior_at(v3(a[0], a[1])) as u32 as u64;
            }
            0xC3D4_FD79_7BAE_1782 => {
                pending(3);
                if a[1] % 16 != 0 || a[2] % 8 != 0 {
                    self.errors.push("misaligned pointer to the interior's record".into());
                }
                let which = if a[0] == 556 { 555 } else { a[0] as i32 };
                if let Some((_, name, [x, y, z], _)) = self.rooms.iter().find(|c| c.0 == which) {
                    unsafe {
                        *(a[1] as *mut [f32; 4]) = [*x, *y, *z, 0.0];
                        *(a[2] as *mut u64) = *name;
                    }
                }
            }
            0xB368_96BA_43D6_5676 => {
                pending(4);
                if a[3] == 0 {
                    // Without the room the game does nothing.
                    return 0;
                }
                if a[3] != room_key(a[2] as i32) as u64 {
                    self.errors.push(format!("room {:08X} in the interior {}", a[3], a[2]));
                }
                if let Some(o) = self.object(a[0], "put in the interior") {
                    o.interior = a[2] as i32;
                }
            }
            0x3D4E_6E66_37D3_0DF7 => r[0] = (self.minutes.rem_euclid(1440) / 60) as u64,
            0x47DC_2440_B1E9_DDCE => r[0] = (self.minutes.rem_euclid(60)) as u64,
            0x9CE6_1954_D5D6_3565 => {
                pending(4);
                if a[2] % 16 != 0 || a[3] % 16 != 0 {
                    self.errors.push("pointer not aligned to 16".into());
                }
                let [_, y, z] = v3(a[0], a[1]);
                // What the point is over, or some floor right under it.
                let solid = self.solids.iter().filter(|s| (s.0..s.1).contains(&y) && s.2 <= z).map(|s| s.2).max_by(f32::total_cmp);
                unsafe { *(a[2] as *mut f32) = solid.unwrap_or(z - 1.02) };
                r[0] = 1;
            }
            0xB7AE_79EB_148B_BA50 => unsafe {
                *(a[0] as *mut i32) = 1920;
                *(a[1] as *mut i32) = 1080;
            },
            0x5649_5345_4742_4153 => r[0] = BASE,
            EXISTS => r[0] = !self.lacks.contains(&a[0]) as u64,
            0x5649_5345_4352_4F31 => {
                pending(4);
                if a[3] != 0 {
                    self.errors.push("object requested with physics".into());
                }
                // VISE refuses it outside the map.
                if !self.refuse_objects && v3(a[1], a[2]).iter().all(|n| n.abs() < 32768.0) {
                    // A keypad has its origin far below its body, and it is the body that goes to the point.
                    let [x, y, z] = v3(a[1], a[2]);
                    self.incoming.push((self.frame + self.lag, a[0], [x, y, if a[0] == keypad() { z - KEYPAD_BODY } else { z }]));
                    r[0] = 1;
                }
            }
            0xB6C9_BC96_1EBC_05DD => {
                pending(6);
                let (pos, radius) = (v3(a[0], a[1]), f32::from_bits(a[2] as u32));
                let body = |o: &Object| [o.pos[0], o.pos[1], o.pos[2] + if o.model == keypad() { KEYPAD_BODY } else { 0.0 }];
                let near = self.objects.iter().filter(|o| o.model == a[3] && distance(body(o), pos) <= radius && (a[5] == 0 || !o.of_street))
                    .min_by(|x, y| distance(body(x), pos).total_cmp(&distance(body(y), pos)));
                if let Some(o) = near {
                    r[0] = o.id;
                }
            }
            0x78DD_3D9C_6CE6_EBD9 => {
                let id = unsafe { *(a[0] as *const u64) };
                match self.object(id, "erase").map(|o| o.of_street) {
                    None => self.errors.push("deleted what does not exist".into()),
                    Some(true) => self.errors.push("deleted a thing of the streets".into()),
                    Some(false) => {}
                }
                let q = self.frame;
                self.objects.iter_mut().filter(|o| o.id == id).for_each(|o| o.vanishes_at = q + 4);
                self.erased_count.push(id);
            }
            0x8035_4D9F_D1E3_C19F => {
                pending(11);
                self.next += 1;
                let id = self.next as i32;
                let (pos, on) = (v3(a[1], a[2]), Some(a[3]).filter(|h| *h != 0));
                if on.is_some() || a[7] != 0 {
                    self.errors.push("a button over the head of someone: what is asked of people goes in the options of who is faced".into());
                }
                self.dots.push(PromptDot { id, pos, on, text: String::new(), complete: false });
                r[0] = id as u64;
            }
            0x5649_5345_4950_5431 => match self.dots.iter_mut().find(|b| b.id == a[0] as i32) {
                Some(b) => b.text = text(a[1] as *const i8),
                None => self.errors.push("text on a prompt that does not exist".into()),
            },
            0x1E21_83CF_A847_6A5B => {}
            0xBBCA_C00C_33D6_CC3C => r[0] = self.dots.iter().any(|b| b.id == a[0] as i32 && b.complete) as u64,
            0xBF30_72E0_CFFA_E89E => r[0] = self.dots.iter().any(|b| b.id == a[0] as i32) as u64,
            0x00F6_E261_8E1D_85F7 => {
                if !self.dots.iter().any(|b| b.id == a[0] as i32) {
                    self.errors.push("removed a prompt that does not exist".into());
                }
                self.dots.retain(|b| b.id != a[0] as i32);
            }
            0x0969_2FFD_AAB2_62AC => {
                pending(3);
                if v3(a[1], a[2])[2] > 100.0 {
                    self.errors.push("icon in the sky".into());
                }
                if !(self.on_map[1] > 0 && is_crown(a[0] as u32) || a[0] as u32 == ENEMY_STYLE || is_job(a[0] as u32) || GAME_STYLES.iter().any(|s| joaat(s) == a[0] as u32)) {
                    self.errors.push(format!("icon with style {:08X}, which the map does not have", a[0]));
                }
                self.next += 1;
                // Never the number of one of the game's own places.
                let id = 0x10_0000 + self.next as i32;
                self.icons.push(Icon { id, style: a[0] as u32, pos: v3(a[1], a[2]), name: 0, script: self.frame % 2, modifier: 0 });
                r[0] = id as u64;
            }
            0x40E9_21D0_99D2_C9B5 => {
                pending(2);
                let (number, modifier) = (a[0] as i32, a[1] as u32);
                if let Some(o) = self.official.values_mut().find(|o| o.number == Some(number)) {
                    if self.on_map[2] == 0 || modifier & 0xFF00_0000 != TURF_STYLE || o.wears.contains(&modifier) {
                        self.errors.push(format!("{modifier:08X} on an icon of the game with {:08X?}", o.wears));
                    }
                    if self.no_colors {
                        self.refused += 1;
                    } else {
                        o.wears.push(modifier);
                        r[0] = 1;
                    }
                } else {
                    match self.icons.iter_mut().find(|i| i.id == number) {
                        Some(i) if is_job(i.style) && modifier == joaat("BLIP_MODIFIER_SHORT_RANGE") => (i.modifier, r[0]) = (modifier, 1),
                        _ => self.errors.push(format!("modifier {modifier:08X} on icon {number}")),
                    }
                }
            }
            0xC287_3E90_4FA6_2842 => {
                pending(2);
                if let Some(o) = self.official.values_mut().find(|o| o.number == Some(a[0] as i32)) {
                    o.wears.retain(|m| *m != a[1] as u32);
                }
            }
            0xF812_ADA3_8B08_B2CD => {
                pending(3);
                match self.official.values_mut().find(|o| o.number == Some(a[0] as i32)) {
                    Some(o) if a[2] == 0 => o.figure = a[1] as u32,
                    _ => self.errors.push(format!("figure {:08X} on icon {}", a[1], a[0])),
                }
            }
            0xAD99_F2BE_BF0B_1BA8 => {
                pending(1);
                r[0] = PLACES.iter().position(|p| p.id == a[0] as u32).filter(|i| self.explored.contains(i)).map_or(0, |_| 3);
            }
            // An icon on a person: the real game answers zero to every way of asking for it.
            0x2591_839E_DC08_B3D0 => self.errors.push("icon on a person, which this game does not make".into()),
            0x4B59_29AF_D4A6_BC22 => {
                pending(2);
                if !PLACES.iter().any(|p| p.id == a[0] as u32) {
                    self.errors.push(format!("hid the icon of {:08X}, which is not a place", a[0]));
                }
                if a[1] != 0 { self.hidden.insert(a[0] as u32) } else { self.hidden.remove(&(a[0] as u32)) };
            }
            0xD1BB_E23B_A6FE_756F => {
                pending(1);
                r[0] = self.hidden.contains(&(a[0] as u32)) as u64;
            }
            0x0CC0_B6F6_B3F6_09C7 => {
                pending(2);
                if a[0] != 0 {
                    self.errors.push("destination of another player".into());
                }
                match self.icons.iter().find(|i| i.id == a[1] as i32).map(|i| i.pos) {
                    Some(pos) if self.takes_destination[0] => self.destination = Some((pos, true)),
                    Some(_) => {}
                    None => self.errors.push("route to an icon that does not exist".into()),
                }
            }
            0x43D5_F41A_ED04_7FF0 => {
                pending(4);
                if self.takes_destination[1] {
                    self.destination = Some(([0, 1, 2].map(|i| f32::from_bits(a[i] as u32)), true));
                }
            }
            0x3954_A11B_DFD4_E440 => {
                pending(0);
                r[0] = self.destination.is_some() as u64;
            }
            0x3C08_78C4_D64C_F2F8 => {
                pending(0);
                (r[0], r[1]) = pack_v3(self.destination.map_or([0.0; 3], |d| d.0));
            }
            0xFDF2_CBC6_0573_BE17 => {
                pending(0);
                if self.destination.take().is_none_or(|d| !d.1) {
                    self.errors.push("took away a destination the mod did not set".into());
                }
            }
            0xDDBB_343E_2839_E45E => {
                pending(2);
                match self.icons.iter_mut().find(|i| i.id == a[0] as i32) {
                    Some(i) => i.name = a[1] as u32,
                    None => self.errors.push("name on an icon that does not exist".into()),
                }
            }
            0x6842_59FC_DFE3_CE68 => {
                pending(1);
                (r[0], r[1]) = pack_v3(self.icons.iter().find(|i| i.id == a[0] as i32).map_or([0.0; 3], |i| i.pos));
            }
            0xB855_5AB5_0D3C_3625 => {
                pending(1);
                let id = a[0] as *mut i32;
                match self.icons.iter().position(|i| i.id == unsafe { *id }) {
                    Some(n) if self.icons[n].script < 0 => self.errors.push("removed someone else's icon".into()),
                    Some(n) if self.icons[n].script == self.frame % 2 => {
                        self.icons.remove(n);
                        unsafe { *id = 0 };
                    }
                    Some(_) => {}
                    None => self.errors.push("removed an icon that does not exist".into()),
                }
            }
            0x5649_5345_4341_5331 => {
                pending(2);
                let checksum = a[1] as i64;
                if a[0] as u32 == BUCKME {
                    if checksum != 0 {
                        self.errors.push("added straight to BuckMe's bucket: the game would start refusing it".into());
                    }
                    r[0] = if self.no_buckme { -1i64 as u64 } else { self.bank as u64 };
                    return 0;
                }
                if a[0] as u32 != WALLET {
                    self.errors.push("another bucket".into());
                }
                if checksum != 0 {
                    if !self.bills.is_empty() {
                        self.errors.push("touched the money before the game did the previous math".into());
                    }
                    if self.wallet + checksum < 0 {
                        self.errors.push("charged more than there was".into());
                    }
                    if !self.refuse_bill {
                        self.bills.push((self.frame + 3, checksum));
                    }
                }
                r[0] = (self.wallet + checksum) as u64;
            }
            0x5649_5345_424B_4442 => {
                let v = a[0] as i64;
                r[0] = if self.no_buckme || !self.debits.is_empty() {
                    -1
                } else if self.bank >= v {
                    self.debits.push((self.frame + 3, v));
                    v
                } else {
                    0
                } as u64;
            }
            0xF863_0943_0166_4992 => {
                pending(3);
                self.disabled += 1;
                self.off.push(a[1] as u32);
            }
            0x6A8D_A5B5_0C5D_E432 => {
                pending(2);
                let action = a[1] as u32;
                let down = self.controls_down().contains(&action) || self.gives_up && action == 0xDB8D_69B8;
                r[0] = (a[0] == 0 && !self.off.contains(&action) && down) as u64;
            }
            0x11D6_124E_121B_891A => self.alone.push(a[1] as u32),
            0xBB8C_F526_75D3_F118 => assert_eq!(a[0], 0x8646_6347),
            0xE374_C7EB_3033_87C6 => self.order = a[0] as i32,
            0x045C_4FA1_175D_A798 => {
                pending(3);
                if (a[0], a[1] as u32, f32::from_bits(a[2] as u32)) == (0, PHONE_KEY, 1.0) {
                    self.phone_asked += 1;
                    if !self.phone {
                        self.open_phone(FADED);
                    }
                    return 0;
                }
                if (a[0], a[1] as u32, f32::from_bits(a[2] as u32)) != (0, 0x3085_88E6, 1.0) {
                    self.errors.push("another control".into());
                }
                self.back_on_pad += 1;
                if self.back_on_pad == 2 && self.manner.lowers == 1 {
                    self.phone_back();
                }
            }
            0xC9C4_698B_3094_82AE => {
                pending(2);
                r[0] = if self.phone { self.manner.model } else { 0 };
            }
            0xC0E4_642E_6547_8112 => {
                pending(3);
                if a[0] != PLAYER || a[2] as i32 != -1 {
                    self.errors.push("phone state".into());
                }
                self.phone &= self.manner.lowers != 3;
            }
            0x90BB_F180_2913_0F9D => {
                pending(4);
                if (a[0], a[2], a[3]) != (PLAYER, 0, 0) {
                    self.errors.push("delete the phone".into());
                }
                self.phone &= self.manner.lowers != 4;
            }
            0x1C97_BB4B_5767_1734 => {
                pending(4);
                // With the flag on, or the size of the phone's, the game hands over the phone's own screen.
                if (a[2], a[3]) != (0x1C, 0) || (a[0], a[1]) == (512, 512) {
                    self.errors.push(format!("screen requested another way: {:?}", &a[..4]));
                }
                if self.panel.is_some() {
                    self.errors.push("asked for the second screen without releasing the first".into());
                }
                r[0] = self.manner.screen as u32 as u64;
                self.panel = (self.manner.screen == MOD_SCREEN).then(Panel::default);
            }
            0xB349_B422_3936_5CDF => {
                pending(1);
                let q = self.frame;
                match self.panel.take() {
                    Some(k) if a[0] as i32 == MOD_SCREEN => {
                        if self.hand.as_ref().is_some_and(|m| m.screen == MOD_SCREEN) {
                            self.errors.push("released the screen the phone is showing: the glass would go blank".into());
                        }
                        if q - k.painted_at.max(k.seen_at) < 10 {
                            self.errors.push(format!("released a screen used {} frames ago: the game would crash", q - k.painted_at.max(k.seen_at)));
                        }
                    }
                    _ => self.errors.push(format!("released screen {}, which is not its own", a[0] as i32)),
                }
            }
            0x05DB_53CE_80F9_4EE6 => {
                pending(3);
                self.phone(a[0], "phone screen");
                // As in the game: it always answers the screen it made, even with another one attached.
                r[0] = if a[2] == 0 { GAME_SCREEN as u64 } else { u32::MAX as u64 };
            }
            0x8322_B519_6D98_C143 => {
                pending(4);
                let (screen, draws) = (a[3] as i32, self.panel.as_ref().map(|k| k.draws));
                match (screen, draws) {
                    (GAME_SCREEN, _) => {}
                    (MOD_SCREEN, Some(3..)) => self.placed += 1,
                    _ => self.errors.push(format!("attached screen {screen} to the phone, with {draws:?} frames drawn: it would show garbage")),
                }
                if let Some(m) = self.phone(a[0], "attach the screen") {
                    m.screen = screen;
                }
            }
            0xD72A_98A8_1AAF_321E => {
                pending(1);
                self.target = a[0] as i32;
                if self.target != 0 && (self.target != MOD_SCREEN || self.panel.is_none()) {
                    self.errors.push(format!("went to draw on screen {}, which is not its own", self.target));
                }
            }
            0x5649_5345_5458_4C47 => {
                pending(3);
                // Like VISE 0.9.8: the size without the final zero, and 0 without the text or if it does not fit.
                let t = self.overridden.get(&(a[0] as u32)).or(self.texts.get(&(a[0] as u32))).cloned().unwrap_or_default();
                let fits = t.len() < a[2] as usize;
                unsafe {
                    let to = a[1] as *mut u8;
                    std::ptr::copy_nonoverlapping(t.as_ptr(), to, if fits { t.len() } else { 0 });
                    *to.add(if fits { t.len() } else { 0 }) = 0;
                }
                r[0] = if fits { t.len() as u64 } else { 0 };
            }
            0x9F47_B86C_D5A2_8148 => {
                pending(15);
                let f = |i: usize| f32::from_bits(a[i] as u32);
                let (x, y, w, h) = (f(2), f(3), f(4), f(5));
                if a[7..11] != [255; 4] {
                    self.errors.push("image with another color".into());
                }
                // A screen of an object only gets the drawings of the default order.
                if self.order != if self.target == 0 { SCREEN_ORDER } else { DEFAULT_ORDER } {
                    self.errors.push(format!("drawing at order {} with target {}", self.order, self.target));
                }
                let image = self.contents.get(&a[0]).copied().unwrap_or(0);
                let Some((iw, ih, last_seen)) = self.images.get_mut(&a[0]) else {
                    self.errors.push("drew an image that does not exist".into());
                    return 0;
                };
                *last_seen = self.frame;
                // The plain color under the windows of the glass goes without its edge, which the game would blend.
                let under = (*iw, *ih) == (16, 16);
                if [f(6), f(11), f(12), f(13), f(14)] != if under { [0.0, 0.25, 0.25, 0.75, 0.75] } else { [0.0, 0.0, 0.0, 1.0, 1.0] } {
                    self.errors.push("image rotated or in pieces".into());
                }
                let of_phone = under || matches!((*iw, *ih), (576, 512 | 516));
                if x - w / 2.0 < -0.001 || y - h / 2.0 < -0.001 || x + w / 2.0 > 1.001 || y + h / 2.0 > 1.001 {
                    self.errors.push(format!("drawing outside the screen: {x} {y} {w} {h}"));
                }
                if self.target != 0 {
                    if !of_phone {
                        self.errors.push(format!("image of {iw}x{ih} on the phone"));
                    }
                    self.in_panel.push((image, [x - w / 2.0, y - h / 2.0, w, h]));
                    return 0;
                }
                // One pixel of the image is one pixel of the screen, or the letters blur. The dark veil (192 x 108) and the
                // halves of the glass are made to stretch.
                let stretches = of_phone || (*iw, *ih) == (192, 108);
                if !stretches && ((w * 1920.0 - *iw as f32).abs() > 0.1 || (h * 1080.0 - *ih as f32).abs() > 0.1) {
                    self.errors.push(format!("image of {iw}x{ih} stretched to {}x{}", w * 1920.0, h * 1080.0));
                }
                self.draws.push((0, image, [x - w / 2.0, y - h / 2.0, w, h]));
            }
            0x8D4D_B9B0_A2CE_7065 => {
                pending(15);
                let f = |i: usize| f32::from_bits(a[i] as u32);
                let (x, y, w, h) = (f(2), f(3), f(4), f(5));
                if a[0] != a[1] || a[7..11] != [255; 4] || f(6) != 0.0 {
                    self.errors.push("picture drawn another way".into());
                }
                if self.pictures.get(&a[0]).is_none_or(|q| self.frame <= *q) {
                    self.errors.push(format!("drew the picture {:016X}, which is not loaded", a[0]));
                }
                if self.order != if self.target == 0 { SCREEN_ORDER } else { DEFAULT_ORDER } {
                    self.errors.push(format!("picture at order {} with target {}", self.order, self.target));
                }
                if !(0.0..f(13)).contains(&f(11)) || !(0.0..f(14)).contains(&f(12)) || f(13) > 1.0 || f(14) > 1.0 {
                    self.errors.push(format!("piece of a picture: {:?}", [f(11), f(12), f(13), f(14)]));
                }
                if w <= 0.0 || h <= 0.0 || x - w / 2.0 < -0.001 || y - h / 2.0 < -0.001 || x + w / 2.0 > 1.001 || y + h / 2.0 > 1.001 {
                    self.errors.push(format!("picture outside the screen: {x} {y} {w} {h}"));
                }
                self.drawn.push((a[0], [x - w / 2.0, y - h / 2.0, w, h]));
            }
            0x397C_A033_246E_825A => pending(0),
            _ => {
                if !self.world(h, &a, r) {
                    self.errors.push(format!("unknown function {h:016X}"));
                    return 6;
                }
            }
        }
        0
    }

    fn next_frame(&mut self) {
        self.lines = [0, self.lines[1].max(self.lines[0])];
        // The numbers of the keyboard also choose a gun, outside the game.
        let numbers = KEYS.with_borrow(|k| (0..10).filter(|d| self.in_front && k[0x30 + d]).fold(0u16, |all, d| all | 1 << d));
        let pressed = numbers & !std::mem::replace(&mut self.numbers, numbers);
        if pressed != 0 {
            self.in_hand_now = 0x6000 + pressed.trailing_zeros();
        }
        self.worst_loose = self.worst_loose.max(self.draws.len() + self.drawn.len());
        self.drawn_before = std::mem::take(&mut self.drawn);
        self.turn_panel();
        self.worst_deliveries = self.worst_deliveries.max(std::mem::take(&mut self.deliveries));
        self.draws_before = std::mem::take(&mut self.draws);
        if self.target != 0 {
            self.errors.push(format!("the frame ended with the drawings going to screen {}", self.target));
        }
        if ![0, DEFAULT_ORDER].contains(&self.order) {
            self.errors.push(format!("the frame ended with the drawing at order {}", self.order));
        }
        self.frame += 1;
        let q = self.frame;
        self.turn_officials(q);
        self.turn_phone(q);
        let touched = self.taps.last().is_some_and(|t| t.1);
        let pad = GAME_PAD.get() | BUTTONS.get().unwrap_or(0);
        let by_key = KEYS.with_borrow(|t| t[self.back_key as usize]);
        let now = [by_key || pad & 0x2000 != 0, pad & 0x1000 != 0 || KEYS.with_borrow(|t| t[ENTER as usize])];
        if now[0] && !self.before[0] && (!touched || self.manner.lowers == 2) {
            self.back_at.push(q + 2);
        }
        if now[1] && !self.before[1] {
            self.open_at.push(q + 2);
        }
        self.before = now;
        if self.back_at.iter().any(|t| *t == q) {
            self.phone_back();
        }
        if self.open_at.contains(&q) {
            self.phone_accept();
        }
        self.known_before = self.known;
        if q == self.known_at && self.phone {
            self.known = self.highlight;
        }
        // Four icons in a row: up and down go four, left and right one, and nothing goes around.
        // With another window in front the game stands still, and hears neither the keys nor the pad.
        let arrows = KEYS.with_borrow(|t| std::array::from_fn(|i| self.in_front && (t[[TOP, BOTTOM, LEFT, RIGHT][i] as usize] || pad & 1 << i != 0)));
        let off = std::mem::take(&mut self.off);
        let shows = |key: u32| self.options.iter().any(|o| o.shows && o.action == key);
        if shows(OPTION_KEYS[0]) && ![DROP_WEAPON, PHONE_KEY].iter().all(|a| off.contains(a)) || shows(LINE_KEYS[2]) && !ON_THE_LAST.iter().all(|a| off.contains(a)) {
            self.errors.push("the key of the first option also throws the gun of the player on the ground, or opens the phone".into());
        }
        if self.drops_options {
            self.options.clear();
        }
        for o in &mut self.options {
            o.pressed = false;
            o.held = if o.shows && self.holds == Some(o.action) { o.held + 1 } else { 0 };
            o.filled = o.ring > 0 && o.held * 1000 / 30 >= o.ring && !self.silent_rings;
        }
        for (i, action, step) in [(0, 0x911C_B09E, -4), (1, 0x4403_F97F, 4), (2, 0xAD7F_CC5B, -1), (3, 0x65F9_EC5B, 1)] {
            let works = self.manner.arrows_leak || !off.contains(&action);
            let to = self.slot(self.highlight) + step;
            if !(self.phone && works && arrows[i] && !self.arrows[i]) {
                continue;
            }
            if (0..self.icons_here()).contains(&to) {
                self.move_to(self.icon(to));
            } else if self.pages > 1 && !self.lost && (step, self.page) == (4, 0) || (step, self.page) == (-4, 1) && !self.lost {
                self.turn_page(step > 0);
            }
        }
        self.arrows = arrows;
        let alone = std::mem::take(&mut self.alone).contains(&0x3085_88E6);
        self.heard = [now[0], self.heard[0], self.heard[1]];
        let crouching = self.heard[2] && !alone;
        self.crouches += (crouching && !self.crouching) as usize;
        self.crouching = crouching;
        self.back_at.retain(|t| *t > q);
        self.open_at.retain(|t| *t > q);
        for (_, model, pos) in self.incoming.iter().filter(|v| v.0 <= q) {
            self.next += 1;
            let inside = if *model == keypad() { self.interior_of_thing(*pos) } else { 0 };
            self.objects.push(Object { id: self.next + 1000, model: *model, pos: [pos[0] + 0.03, pos[1], pos[2] - 0.05], heading: 0.0, frozen: false, interior: inside, vanishes_at: i32::MAX, held_by: None, of_street: false, taken: false, moved_at: q });
        }
        self.incoming.retain(|v| v.0 > q);
        self.objects.retain(|o| o.vanishes_at > q);
        self.wallet += self.bills.iter().filter(|c| c.0 <= q).map(|c| c.1).sum::<i64>();
        self.bills.retain(|c| c.0 > q);
        self.bank -= self.debits.iter().filter(|c| c.0 <= q).map(|c| c.1).sum::<i64>();
        self.debits.retain(|c| c.0 > q);
        self.turn_world(q);
    }
}

/// People, vehicles, fights, routes and messages.
impl Game {
    fn person(&mut self, id: u64, usage: &str) -> Option<&mut Person> {
        if !self.people.iter().any(|x| x.id == id) {
            self.errors.push(format!("{usage} with someone who is not in the game"));
        }
        self.people.iter_mut().find(|x| x.id == id)
    }
    fn add_person(&mut self, model: u64, pos: V3, heading: f32, of_mod: bool) -> u64 {
        self.next += 1;
        let id = PEOPLE + self.next;
        // Never the same twice in a row.
        self.outfits_made += 1;
        let outfit = 0x0F17_0000 + self.outfits_made % 7;
        self.people.push(Person {
            outfit, born: self.frame, tough: 0, nature: 0, ways: Default::default(), told: 0, said: vec![], voice: 0, ground: None, style: 0,
            id, model, pos, heading, health: 200, whole: 200, side: if of_mod { self.birth_side } else { 0x02B8_FA80 }, grouped: false, gesture: false, leaves: false, up_at: i32::MAX, seat: None, calm: false, surrendered: false, holds_fire: false, arrests: false, aims: false, brawls: false, leaves_car: true, far: 2.5, lets_by: false, of_mod, marked: -1, hidden: of_mod, guns: vec![], task: Task::Still, interior: 0,
        });
        id
    }
    /// The people the mod put in the game.
    fn of_mod(&self) -> Vec<&Person> {
        self.people.iter().filter(|x| x.of_mod).collect()
    }
    /// Someone leaves without the mod asking; what they carried stays in the air.
    fn take_away(&mut self, id: u64) {
        self.people.retain(|x| x.id != id);
        self.objects.iter_mut().filter(|o| o.held_by == Some(id)).for_each(|o| o.held_by = None);
        // What the game made for them goes too.
        self.dots.retain(|b| b.on != Some(id));
    }
    /// The player sees this point.
    fn in_view(&self, p: V3) -> bool {
        let me = self.player.unwrap_or_default();
        let (s, c) = self.heading.sin_cos();
        let (x, y) = (p[0] - me[0], p[1] - me[1]);
        distance(p, me) < 60.0 && -s * x + c * y > 0.5 * x.hypot(y)
    }
    /// The vehicle someone is in, at the wheel or not.
    fn vehicle_of(&self, id: u64) -> Option<u64> {
        let seat = self.people.iter().find(|x| x.id == id).and_then(|x| x.seat);
        seat.map(|s| s.0).or_else(|| self.vehicles.iter().find(|v| v.driver == Some(id)).map(|v| v.id))
    }
    fn seat_taken(&self, vehicle: u64, seat: i32) -> bool {
        match seat {
            -1 => self.vehicles.iter().any(|v| v.id == vehicle && v.driver.is_some()),
            _ => self.people.iter().any(|x| x.seat == Some((vehicle, seat))),
        }
    }
    /// The icons of the game's own places come and go some frames after they are asked to. The figure is the one of the moment
    /// in which each one is made.
    fn turn_officials(&mut self, q: i32) {
        for i in (0..PLACES.len()).filter(|i| PINS[*i] != Pin::Nothing) {
            let shows = self.explored.contains(&i) && !self.off_the_map.contains(&i) && !self.hidden.contains(&PLACES[i].id);
            let o = self.official.entry(i).or_insert(Official { number: None, figure: 0, wears: vec![], due: 0, times: 0 });
            if shows == o.number.is_some() {
                // One that never comes back stays that way.
                o.due = o.due.max(q + 5);
            } else if q >= o.due {
                o.times += 1;
                let own = FACTIONS.get(PLACES[i].owner as usize).map_or(LOCALS_SPRITE, |f| f.sprite);
                (o.figure, o.wears) = (self.swaps.get(&own).copied().unwrap_or(own), vec![OF_THE_STORY]);
                let space = self.moved.get(&i).copied().unwrap_or(i);
                o.number = shows.then_some((space as i32) << 8 | 1 + o.times % 0x7E);
            }
        }
        if self.official.values().all(|o| o.number.is_none()) {
            MEMORY.with_borrow_mut(|m| m.clear());
            return;
        }
        let mut d = vec![0u8; RESERVE_END];
        let mut put = |at: usize, b: &[u8]| d[at..at + b.len()].copy_from_slice(b);
        let at = |n: usize| (RESERVE + n as u64).to_le_bytes();
        put(0, &at(BLIPS));
        put(8, &0x150u32.to_le_bytes());
        put(0xC, &(ROOM as u32).to_le_bytes());
        put(0x28, &at(STATES));
        put(0x30, &0xFF_FFFFu32.to_le_bytes());
        put(KINDS + 0x28, &(BASE + 0x7C_E900).to_le_bytes());
        put(KINDS + 0x40 + 0x28, &(BASE + 0x42_7C50).to_le_bytes());
        (0..ROOM).for_each(|n| put(STATES + n * 4, &0x8000_0000u32.to_le_bytes()));
        for (i, o) in &self.official {
            let Some(number) = o.number else { continue };
            let space = number as usize >> 8;
            let here = BLIPS + space * 0x150;
            let front = PINS[*i] == Pin::Front;
            put(STATES + space * 4, &((number as u32) << 24 | 0xFF_FFFF).to_le_bytes());
            put(here + 0x44, &(o.wears.len() as u32).to_le_bytes());
            put(here + 0x48, &at(LISTS + i * 0x40));
            o.wears.iter().enumerate().for_each(|(n, m)| put(LISTS + i * 0x40 + n * 4, &m.to_le_bytes()));
            put(here + 0x88, &if front { 0xF41D_8A37u32 } else { 0x50A1_2A3A }.to_le_bytes());
            put(here + 0xB0, &at(SPOTS + i * 0x40));
            put(here + 0x100, &o.figure.to_le_bytes());
            put(here + 0x140, &number.to_le_bytes());
            put(SPOTS + i * 0x40, &at(KINDS + if front { 0x40 } else { 0 }));
            // In the middle of the ground, from one side to the other, or by the shop.
            let middle = |c: usize| {
                let (from, to) = GROUNDS[*i].iter().fold((f32::MAX, f32::MIN), |(from, to), v| (from.min(v[c]), to.max(v[c])));
                if front { PLACES[*i].pos[c] + 4.0 } else { (from + to) / 2.0 }
            };
            (0..2).for_each(|c| put(SPOTS + i * 0x40 + if front { 0x10 } else { 0x30 } + c * 4, &middle(c).to_le_bytes()));
        }
        // One that is not of a place, over one of them, and one that is going away.
        for (n, style, leaving) in [(ROOM - 1, 0xC43F_3A7Cu32, 0u8), (ROOM - 2, 0x50A1_2A3A, 1)] {
            let here = BLIPS + n * 0x150;
            put(STATES + n * 4, &0x01FF_FFFFu32.to_le_bytes());
            put(here + 0x88, &style.to_le_bytes());
            put(here + 0xB0, &at(SPOTS));
            put(here + 0x140, &((n as u32) << 8 | 1).to_le_bytes());
            put(here + 0x14A, &[leaving]);
        }
        MEMORY.with_borrow_mut(|m| *m = [(RESERVE, d), (BASE + 0x7BC_6828, RESERVE.to_le_bytes().to_vec())].into());
    }
    /// The game loaded a save: nothing of before is in the world.
    fn new_world(&mut self) {
        self.generation += 1;
        self.dots.clear();
        self.icons.clear();
        // The game does not write them in the save.
        self.hidden.clear();
        self.official.clear();
        self.people.clear();
        self.sites.clear();
        self.vehicles.clear();
        self.births.clear();
        self.objects.clear();
        self.incoming.clear();
        self.options.clear();
        self.clothes.clear();
        self.player_car = None;
        self.player_health = 200;
        self.vehicles_made = 0;
        // Whoever was not drawn may stay like that: nobody told the game otherwise.
        (self.camera, self.held_by) = (None, None);
        self.doors.iter_mut().for_each(|d| d.here_at = None);
    }

    fn world(&mut self, n: u64, a: &[u64; 32], r: &mut [u64; 4]) -> bool {
        let f = |i: usize| f32::from_bits(a[i] as u32);
        let h = n;
        match h {
            0xD1F0_E988_2BD4_2914 => r[0] = (a[0] == PLAYER && self.player.is_some() || self.people.iter().any(|x| x.id == a[0]) || self.vehicles.iter().any(|x| x.id == a[0]) || self.objects.iter().any(|x| x.id == a[0])) as u64,
            0x18AF_B445_82A4_E077 => {
                r[0] = if a[0] == PLAYER { self.player_health <= 0 } else if let Some(v) = self.vehicles.iter().find(|v| v.id == a[0]) { v.health <= 0 } else { self.person(a[0], "is dead").is_some_and(|x| x.health <= 0) } as u64
            }
            0x6BB6_83FC_651C_CE47 => r[0] = self.character as u64,
            0x389F_90D3_7989_AB34 => {
                let (from, to) = (v3(a[0], a[1]), v3(a[2], a[3]));
                if (a[4], a[6] as u32, a[7]) != (0, 0xF591_E1D5, 0) || distance(from, to) > 3.0 {
                    self.errors.push(format!("a shot that hurts, is of somebody or comes from far away: {:?}", &a[..11]));
                }
                self.shocks.push((from, to));
                self.stunned_until = self.frame + 60;
            }
            0x4BEC_7117_B045_331C => r[0] = (a[0] == PLAYER && self.frame < self.stunned_until) as u64,
            0xECA7_2F2A_B74C_7793 => {}
            0x92E8_F3C3_EA28_A89F if a[0] == PLAYER => r[0] = 200,
            0x7A68_274A_E991_8309 if a[0] == PLAYER => self.errors.push("the most health the player can have is of the game".into()),
            0x7420_54EA_53D8_9812 if a[0] == PLAYER => self.player_health = a[2] as i32,
            0x158C_3F08_7DC9_7878 => r[0] = if a[0] == PLAYER { self.player_health } else { self.person(a[0], "health").map_or(0, |x| x.health) } as u32 as u64,
            0x92E8_F3C3_EA28_A89F => r[0] = self.person(a[0], "whole health").map_or(0, |x| x.whole) as u32 as u64,
            0x7A68_274A_E991_8309 => {
                if let Some(x) = self.person(a[0], "whole health") {
                    x.whole = a[2] as i32;
                }
            }
            0x7420_54EA_53D8_9812 => {
                if let Some(x) = self.person(a[0], "change of health") {
                    if x.health <= 0 {
                        self.errors.push("gave health to a dead person".into());
                    } else {
                        x.health = (a[2] as i32).min(x.whole);
                    }
                }
            }
            0xD742_B065_B526_9106 => {}
            0x805B_FB35_0036_9134 => {
                r[0] = match self.belongings.iter().find(|b| b.id == a[0]) {
                    Some(b) => !b.gone,
                    None => self.person(a[0], "is visible").is_some_and(|x| !x.hidden),
                } as u64
            }
            // A rule the game already has does nothing, even with the things there again.
            0x6555_4E82_2EC9_F6F5 | 0x8909_DEC5_C0C7_567A => {
                let rule = (a[3], v3(a[0], a[1]), f(2));
                let hides = h == 0x6555_4E82_2EC9_F6F5;
                if hides != self.rules.contains(&rule) {
                    match hides {
                        true => self.rules.push(rule),
                        false => self.rules.retain(|x| *x != rule),
                    }
                    self.belongings.iter_mut().filter(|b| b.model == rule.0 && distance(b.pos, rule.1) <= rule.2).for_each(|b| b.gone = hides);
                }
            }
            0xC15A_CC90_F5FD_6D94 => r[0] = self.lamps.get(&(a[0] as u32)).map_or(0x922E_DF8C, |s| *s) as u64,
            0xD8D8_6CF6_ABAE_9BD1 | 0xC463_19F1_8F5A_A1F3 => {
                let state = if h == 0xC463_19F1_8F5A_A1F3 { OF_THE_HOURS } else { a[1] as u32 };
                match self.lamps.get_mut(&(a[0] as u32)) {
                    Some(s) => *s = state,
                    None => self.errors.push(format!("lights that are not there: {:08X}", a[0])),
                }
            }
            0x2BA2_4037_6BEA_9F2D => r[0] = self.home.is_some_and(|x| x.2 == a[0] as i32) as u64,
            0xEDA0_A7BD_CD7E_F35D => r[0] = self.sets.get(&(a[1] as u32)).is_some_and(|on| *on) as u64,
            0xEE31_28C6_E8B2_F554 | 0xF85A_E000_CC47_E5D3 => {
                if !self.home.is_some_and(|x| x.2 == a[0] as i32) {
                    self.errors.push("a set of an interior that is not there".into());
                }
                self.sets.insert(a[1] as u32, h == 0xEE31_28C6_E8B2_F554);
            }

            0xD225_B15A_307E_896E => r[0] = (a[0] == PLAYER || self.people.iter().any(|x| x.id == a[0])) as u64,
            0x2AD2_42DA_5633_87A9 => r[0] = self.person(a[0], "is arresting").is_some_and(|x| x.arrests) as u64,
            0x9959_D871_B7A6_0E03 => r[0] = self.person(a[0], "in combat").is_some_and(|x| x.task == Task::Fight(a[2]) || a[2] == 0 && matches!(x.task, Task::Fight(_))) as u64,
            0x9DB9_03CF_05D7_01C5 => {
                let q = self.frame + 5;
                self.models.entry(a[0]).or_insert(q);
            }
            0x622A_2E49_ED7C_4747 => r[0] = self.models.get(&a[0]).is_some_and(|q| self.frame >= *q) as u64,
            0xB24B_442E_EC7E_6F09 => {
                r[0] = match self.objects.iter().find(|o| o.id == a[0]) {
                    Some(o) => !o.of_street,
                    None if self.belongings.iter().any(|b| b.id == a[0]) => false,
                    None => self.person(a[0], "whose it is").is_some_and(|x| x.of_mod),
                } as u64
            }
            0xCCDF_F9A5_5E50_E9F7 => r[0] = 3,
            0xF9AC_E1E1_A64A_83B4 => {
                let (p, radius) = (v3(a[0], a[1]), f(2));
                let all: Vec<(u64, V3)> = match a[4] {
                    1 => self.people.iter().map(|x| (x.id, x.pos)).chain(self.player.map(|p| (PLAYER, p))).collect(),
                    2 => self.vehicles.iter().map(|x| (x.id, x.pos)).collect(),
                    3 => self.belongings.iter().map(|x| (x.id, x.pos)).chain(self.doors.iter().filter(|d| d.here_at.is_some()).map(|d| (d.id, d.pos))).collect(),
                    _ => {
                        self.errors.push("search of another kind".into());
                        vec![]
                    }
                };
                self.around = all.into_iter().filter(|x| distance(x.1, p) <= radius).map(|x| x.0).take(60).collect();
                r[0] = self.around.len() as u64;
            }
            0xF054_89ED_D8A5_D1D3 => r[0] = a[0] + 50,
            0xBF98_232B_C004_EAAC | 0xE8C8_E64C_1A87_3751 | 0xAFE3_1A23_E7FE_CC6D => r[0] = self.around[a[0] as usize - 50],
            0xEFAB_646D_8ED4_3960 => self.around.clear(),
            0x5649_5345_5045_4431 | 0x5649_5345_4352_5631 => {
                let vehicle = h == 0x5649_5345_4352_5631;
                let p = v3(a[1], a[2]);
                if !p.iter().all(|n| n.abs() < 32_768.0) {
                    self.errors.push(format!("someone asked for outside the map: {p:?}"));
                }
                if !self.refuse_people && !self.lacks.contains(&a[0]) {
                    self.births.push((self.frame + self.birth_lag, a[0], p, f(3), vehicle));
                    r[0] = 1;
                }
                self.vehicles_made += vehicle as usize;
            }
            0xF7D1_A791_23E6_3D77 if self.objects.iter().any(|o| o.id == a[0]) => self.objects.iter_mut().filter(|o| o.id == a[0]).for_each(|o| o.taken = true),
            0x5E5F_5D67_7AF5_5278 => r[0] = self.sites.len() as u64,
            0x2861_5A54_F669_5440 => {
                if let Some([id, kind, state]) = self.sites.get(a[0] as usize) {
                    let to = a[1] as *mut u32;
                    unsafe {
                        *to.add(5) = *id;
                        *to.add(7) = *state;
                        *to.add(8) = *kind;
                    }
                    r[0] = 1;
                }
            }
            0x47C1_D415_A888_64AA => r[0] = self.person(a[0], "has surrendered").is_some_and(|x| x.surrendered) as u64,
            0x4A30_2195_3243_129D => r[0] = self.person(a[0], "is aiming").is_some_and(|x| x.aims || matches!(x.task, Task::Cover(_) | Task::CoverFrom(..))) as u64,
            0xEBD3_07C0_D2AC_D155 => {
                if a[2] != a[4] || a[6] != 0 || (a[7] as i32, f(9), a[10]) != (-1, 1.0, 0) || !(3.5..12.0).contains(&f(8)) {
                    self.errors.push(format!("aims another way, which can fire: {:?}", &a[..11]));
                }
                self.person(a[2], "covered");
                let armed = self.person(a[0], "cover").map(|x| {
                    (x.task, x.far) = (Task::Cover(a[2]), f(8));
                    !x.guns.is_empty()
                });
                if armed == Some(false) {
                    self.errors.push("aims with no gun".into());
                }
            }
            0x1526_51B8_4D5E_9BBB => {
                if (f(6), f(7)) != (1.0, 0.3) || a[8..13] != [0; 5] {
                    self.errors.push(format!("walks aiming another way, which can fire: {:?}", &a[..13]));
                }
                self.person(a[4], "covered");
                if self.person(a[0], "cover").map(|x| std::mem::replace(&mut x.task, Task::CoverFrom(v3(a[2], a[3]), a[4])) == Task::Still || !x.guns.is_empty()) == Some(false) {
                    self.errors.push("aims with no gun".into());
                }
            }
            0xE152_AEA6_B1DF_64D3 => r[0] = self.person(a[0], "is brawling").is_some_and(|x| x.brawls) as u64,
            0xF5C1_568E_3496_F097 => r[0] = self.person(a[0], "is armed").is_some_and(|x| !x.guns.is_empty()) as u64,
            0x9DD6_2CE8_2F48_514A => r[0] = self.held_by.filter(|_| a[0] == PLAYER).unwrap_or(0),
            0x5081_73E1_31D0_A03C | 0xB3D7_36E9_E262_BAFF => {
                if a[0] != PLAYER_GROUP || !(a[2] == 2 || [f(2), f(3), f(4)] == [4.0, 3.0, 4.0]) {
                    self.errors.push(format!("the group stands another way: {:?}", &a[..5]));
                }
            }
            0xA8FE_D254_7BDA_3A0F if a[0] == PLAYER => r[0] = self.in_hand_now as u64,
            0xAB68_83F3_5209_6D4D if a[0] == PLAYER => self.in_hand_now = if a[2] as u32 == BARE_HANDS { 0 } else { a[2] as u32 },
            0xE261_8458_F208_96D4 if a[0] == PLAYER => {
                if (a[2], a[3]) != (0, 0) {
                    self.errors.push("the player half drawn".into());
                }
                self.no_body = true;
            }
            0xB886_2654_8BB4_610B => {
                if a[0] != PLAYER || !std::mem::take(&mut self.no_body) {
                    self.errors.push("showed someone who was not hidden".into());
                }
            }
            0xD81D_29F4_6746_6460 => {
                if a[0] as u32 != joaat("DEFAULT_SCRIPTED_CAMERA") || self.camera.is_some() {
                    self.errors.push("a second camera, or one of another kind".into());
                }
                self.next += 1;
                self.camera = Some((self.next as i32, false));
                r[0] = self.next;
            }
            0x9EC7_FF37_78D6_A435 | 0x89B0_28FB_EAC5_2BA8 | 0x2802_AEBA_B198_1F49 => {
                let is_it = self.camera.is_some_and(|c| c.0 == a[0] as i32);
                match n {
                    0x89B0_28FB_EAC5_2BA8 => r[0] = is_it as u64,
                    _ if !is_it => self.errors.push("a camera that does not exist".into()),
                    0x2802_AEBA_B198_1F49 => {
                        if self.camera.take().is_some_and(|c| c.1) {
                            self.errors.push("took away the camera the screen shows".into());
                        }
                    }
                    _ => {}
                }
            }
            0x1B6B_D1B0_CCD7_EE98 => match &mut self.camera {
                Some(c) => c.1 = a[0] != 0,
                None if a[0] == 0 => {}
                None => self.errors.push("shows a camera that does not exist".into()),
            },
            0xB462_B7D1_CCF5_FD3E => r[0] = self.doors.iter().any(|d| d.id == a[0] && self.frame >= d.real_at) as u64,
            0x00D3_1BCE_4663_9701 => r[0] = self.doors.iter().find(|d| d.id == a[0]).map_or(0, |d| d.number),
            0x03F7_02CB_2068_322B => r[0] = self.door(a[0], "area").is_some() as u64,
            0xB6A9_7E8E_E814_A32A => r[0] = self.door(a[0], "hold").is_some_and(|d| d.stuck) as u64,
            0x3ADE_A79D_DF95_AD81 => r[0] = self.door(a[0], "lock").is_some_and(|d| d.locked) as u64,
            0xEEBA_5EB6_3ACE_1175 => r[0] = self.door(a[0], "opening").is_some_and(|d| d.open < 0.01) as u64,
            0x3952_69F1_9E3F_424E => {
                const STUCK: u64 = 0x20_0000;
                let mut bad = (a[1], a[2], a[4]) != (1, STUCK | 1, 0) || a[3] & !(STUCK | 1) != 0;
                if let Some(d) = self.door(a[0], "locked") {
                    bad |= a[3] != 0 && d.open >= 0.01;
                    (d.locked, d.stuck, d.touched) = (a[3] & 1 != 0, a[3] & STUCK != 0, true);
                }
                if bad {
                    self.errors.push(format!("locked a door that is open, or another way: {:?}", &a[..5]));
                }
            }
            0xD861_1357_9EC7_9365 => {
                let q = self.frame;
                if ![0.0, 1.0].contains(&f(1)) || (a[2], a[3]) != (0, 2) {
                    self.errors.push(format!("moved a door another way: {:?}", &a[..4]));
                }
                if let Some(d) = self.door(a[0], "moved").filter(|d| !d.locked && !d.stuck) {
                    (d.wants, d.until, d.touched, d.stays_open) = (f(1), q + 150, true, false);
                }
            }
            0x2FAB_5818_2347_222A => {
                if a[1] % 16 != 0 || a[2] % 16 != 0 {
                    self.errors.push("pointer of the corners not aligned to 16".into());
                }
                let w = self.doors.iter().find(|d| DOOR_MODEL + d.number == a[0]).map_or(0.0, |d| d.width);
                unsafe {
                    *(a[1] as *mut [f32; 4]) = [w.min(-0.02), -0.05, 0.0, 0.0];
                    *(a[2] as *mut [f32; 4]) = [w.max(0.02), 0.05, 2.1, 0.0];
                }
                r[0] = 1;
            }
            0x37B2_7ED0_E86B_4B03 | 0xE261_8458_F208_96D4 | 0xF7D1_A791_23E6_3D77 | 0xFE1F_80AD_8D9C_CCDA => {
                if !self.vehicles.iter().any(|v| v.id == a[0]) {
                    let q = self.frame;
                    if let Some(x) = self.person(a[0], "taking care of someone") {
                        x.hidden &= h != 0x37B2_7ED0_E86B_4B03;
                        if h == 0xF7D1_A791_23E6_3D77 {
                            x.marked = q;
                        }
                    }
                }
            }
            0x12C6_863A_44A5_C057 | 0x200D_A365_93CD_037E => {
                match self.vehicles.iter_mut().find(|v| v.id == a[0]) {
                    Some(v) if h == 0x200D_A365_93CD_037E => v.stolen = a[2] != 0,
                    Some(v) => v.owned = a[2] != 0,
                    None => self.errors.push("whose is what is not a vehicle".into()),
                }
            }
            0x0F1D_F8CF_8EFC_EE52 => {
                match self.vehicles.iter_mut().find(|v| v.id == a[0]) {
                    Some(v) => v.awake = true,
                    None => self.errors.push("woke up what is not a vehicle".into()),
                }
            }
            0x3855_BEAA_4F89_FCCE => r[0] = self.person(a[0], "what someone does").is_some_and(|x| a[2] == 207 && x.task == Task::Flee) as u64,
            0x9268_240B_6075_56B2 => {
                if let Some(x) = self.person(a[0], "calm") {
                    x.calm = a[2] == 1;
                }
            }
            0xF043_FD10_68E2_C789 | 0x8371_2836_8F5D_2EEC | 0x0E8B_D0B8_7E65_22A1 | 0x79B6_1FEA_F10E_504E | 0xAE78_6617_524C_0DF9
            | 0xC94D_0257_389D_D3F2 | 0x6504_2FA8_B263_5EFF | 0x4DC1_B684_C39F_98B8 | 0x67DC_25B5_F8FC_46F8 | 0xE2B6_2149_8510_47A3 => {
                self.person(a[0], "ways of someone");
            }
            0xF86A_1FE6_6088_6B8C => {
                if let Some(x) = self.person(a[0], "ways of someone") {
                    x.ways.insert(a[2] as i32, a[3] == 1);
                    if a[2] == 75 {
                        x.leaves_car = a[3] == 1;
                    }
                }
            }
            0x8C68_B7FB_62CE_AE5C => {
                let circle = (v3(a[2], a[3]), f32::from_bits(a[4] as u32));
                if let Some(x) = self.person(a[0], "a ground to defend") {
                    x.ground = Some(circle);
                }
            }
            0xEF8B_AF56_8B2B_1FD7 => {
                if let Some(x) = self.person(a[0], "a ground to leave") {
                    x.ground = None;
                }
            }
            0x8BC5_75A3_7533_FAF9 => {
                if a[3] as i32 > 2 || a[4] != 0 {
                    self.errors.push("a way of fighting out of its range".into());
                }
                if let Some(x) = self.person(a[0], "a way of fighting") {
                    x.style = a[2] as u32;
                }
            }
            // A line, by its name, in the voice of who says it.
            0xD72B_DB9D_71FB_0122 => {
                let order = unsafe { *(a[2] as *const [u64; 10]) };
                if order[2] == 0 || order[2] >> 32 != 0 || [&order[..2], &order[3..]].concat() != [0, 0, 0xA7D9_38A5_FFFF_FFFF, 0x4_0000_0000, 2, 0, 0, 0x0001_0101_0000_0002, 0] {
                    self.errors.push(format!("a line asked for in a way the game does not take: {order:X?}"));
                }
                let (line, frame, has) = (order[2] as u32, self.frame, !self.mute.contains(&(order[2] as u32)));
                if let Some(x) = self.person(a[0], "a line of someone").filter(|x| has && x.voice != 0) {
                    x.said.push((frame, line));
                    r[0] = 1;
                }
            }
            0x86D4_6EAE_7127_A875 => {
                let twice = self.person(a[0], "the voice of someone").is_some_and(|x| std::mem::replace(&mut x.voice, a[2] as u32) != 0);
                if twice || !LOOKS.iter().any(|l| l.voices.contains(&(a[2] as u32))) {
                    self.errors.push(format!("the voice {:08X}, twice: {twice}", a[2]));
                }
            }
            0xAB05_64C4_17F0_A05F => r[0] = self.person(a[0], "the voice of someone").map_or(0, |x| x.voice as u64),
            0x56C9_2433_B567_1DD7 => {
                let frame = self.frame;
                r[0] = self.person(a[0], "listening to someone").and_then(|x| x.said.last().copied()).filter(|s| frame - s.0 < 60).map_or(0, |s| s.1 as u64);
            }
            // The whole way of fighting is copied over what they had. A name the game does not know does nothing.
            0x52D2_DBC8_4749_BCF1 => {
                let known = matches!(a[2] as u32, 0x2B16_1C68 | 0xFF31_A8C6) || FACTIONS.iter().any(|f| f.nature == a[2] as u32);
                if !known {
                    self.errors.push(format!("a way of fighting the game does not know: {:X}", a[2]));
                }
                if let Some(x) = self.person(a[0], "ways of someone").filter(|_| known) {
                    x.nature = a[2] as u32;
                    x.ways.clear();
                    x.leaves_car = true;
                }
            }
            0x9D26_A0FB_8242_2FB7 => r[0] = if a[0] == PLAYER { PLAYER_SIDE } else { self.person(a[0], "side").map_or(0, |x| x.side) } as u64,
            0x7D62_226D_37F5_8B53 => {
                if let Some(x) = self.person(a[0], "change of side") {
                    x.side = a[2] as u32;
                }
            }
            0x4B18_598A_0E9D_1ECC => r[0] = if a[0] == PLAYER && !self.no_group { PLAYER_GROUP } else { 0 },
            0x060B_F441_8394_F3DD => r[0] = (a[0] == PLAYER_GROUP && !self.no_group) as u64,
            0xF011_E5C2_6FC8_F141 => r[0] = PLAYER_GROUP,
            0xAB9A_0431_D587_E69F => {
                if (a[0], a[2], a[4]) != (PLAYER, PLAYER_GROUP, 1) {
                    self.errors.push("the group has another leader".into());
                }
                self.no_group &= self.no_leader;
            }
            0x7301_1B1B_BEFD_387A => self.group_reach = f(2),
            0x4E6F_915D_5756_A313 => {
                if (a[0], a[2]) != (PLAYER_GROUP, 1) {
                    self.errors.push("another group".into());
                }
            }
            0x9A24_CE4A_60CB_7F01 => {
                if a[2] != PLAYER_GROUP {
                    self.errors.push("another group".into());
                }
                // Only who is near the leader is let in.
                // With no leader there is no group to be in.
                let (me, reach) = (self.player.unwrap_or_default(), if self.no_group { 0.0 } else { self.group_reach });
                if let Some(x) = self.person(a[0], "to the group") {
                    x.grouped = distance(x.pos, me) < reach;
                }
            }
            0xCB98_EE6E_644F_E1C7 => r[0] = self.person(a[0], "in the group").is_some_and(|x| x.grouped) as u64,
            0x40BE_3B9C_E6EC_01B3 => {
                // No influence on the police, no critical hits and no surrender: always on.
                match a[2] {
                    222 => _ = self.person(a[0], "flag"),
                    7 | 209 | 801 if a[3] == 1 => _ = self.person(a[0], "flag").map(|x| x.tough += 1),
                    _ => self.errors.push(format!("flag {} of someone, which was never tried", a[2])),
                }
            }
            // Being taken out of the fight, what the wounded do on the ground, the gun that falls, and the damage they do.
            0x2753_BEA2_BB08_AA07 if a[2] == 0 => _ = self.person(a[0], "out of the fight").map(|x| x.tough += 1),
            0x31DD_415D_8CC3_782B => _ = self.person(a[0], "on the ground").map(|x| x.tough += 1),
            0xE2E6_2E57_B895_18D3 if (a[2], a[3]) == (0, 0) => _ = self.person(a[0], "gun that falls"),
            0x3820_10F8_E2E7_29CB if a[2] < 19 && f(3) == 1.5 => _ = self.person(a[0], "damage"),
            // The incident with the police of who the player is, or -1.
            0xC608_3B9E_AAA4_6238 => r[0] = if self.wanted { 9 } else { u32::MAX as u64 },
            0x6D73_8559_B1B4_6693 => {
                self.wanted = false;
                self.called_off += 1;
            }
            0x4C0D_B9B8_D1D0_BDBF => {
                if a[4] != 0 {
                    self.errors.push("would show up out of nowhere next to the player".into());
                }
            }
            0x14F2_E77D_95F8_EDBA => {
                if a[2] != PLAYER && !self.vehicles.iter().any(|v| v.id == a[2]) || (a[4] as i32, f(5)) != (-1, 4.0) || !(1.0..=3.0).contains(&f(6)) {
                    self.errors.push(format!("runs to someone another way: {:?}", &a[..7]));
                }
                if let Some(x) = self.person(a[0], "run to") {
                    x.task = Task::RunTo(a[2], f(6));
                }
            }
            0xB0E1_9074_2894_A84B => {
                let pace = f(4);
                if a[4] >> 32 != 0xFFFF_FFFF || !(1.0..=3.0).contains(&pace) || a[5] != 0 || f(6) != 40_000.0 || a[7..12] != [0; 5] {
                    self.errors.push(format!("runs straight another way: {:?}", &a[..12]));
                }
                if let Some(x) = self.person(a[0], "run straight") {
                    x.task = Task::Straight(v3(a[2], a[3]), pace);
                }
            }
            0x7DDC_3C72_1FC8_40F9 => {
                if (a[2], a[4]) != (PLAYER, 0) {
                    self.errors.push(format!("lets through another way: {:?}", &a[..5]));
                }
                if self.person(a[0], "let through").is_some_and(|x| std::mem::replace(&mut x.lets_by, true)) {
                    self.errors.push("let through twice".into());
                }
            }
            0xFB9C_DD30_93F6_2E7C => {
                if self.person(a[0], "bump again").is_some_and(|x| !std::mem::take(&mut x.lets_by)) {
                    self.errors.push("bumps again without having been let through".into());
                }
            }
            0x126C_E6A6_6E64_1EC1 => {
                if let Some(x) = self.person(a[0], "stand") {
                    x.task = Task::Stand;
                }
            }
            0x9985_AF28_452D_5CEE => {
                if a[2] != 0 {
                    self.errors.push("could take the vehicles of the street".into());
                }
                self.person(a[0], "vehicles of the street");
            }
            0xC876_0534_6745_7493 => {
                let q = self.frame;
                r[0] = self.person(a[0], "outfit").filter(|x| q > x.born + 10).map_or(0, |x| x.outfit) as u64;
            }
            0x191D_55E2_68D6_6BAE => r[0] = self.person(a[0], "look").map_or(0, |x| x.outfit ^ 0x5555) as u64,
            0x5649_5345_4D4F_5231 => {
                if !self.models.contains_key(&a[0]) && !self.people.iter().any(|x| x.model == a[0]) || a[1] == 0 {
                    self.errors.push(format!("clothes of nobody: {:016X} {:08X}", a[0], a[1]));
                }
                self.next += 1;
                self.clothes.push(Clothes { id: self.next, model: a[0], outfit: a[1] as u32, ready_at: self.frame + 12 });
                r[0] = self.next;
            }
            0xFCB8_DFE9_6657_55DB => match self.clothes.iter().find(|c| c.id == a[0]) {
                Some(c) => r[0] = (self.frame >= c.ready_at) as u64,
                None => self.errors.push("clothes the game no longer holds".into()),
            },
            0x33E8_0177_B03D_A5B6 => {
                let q = self.frame;
                let c = self.clothes.iter().find(|c| c.id == a[2] && q >= c.ready_at).copied();
                let model = self.person(a[0], "wear").map(|x| x.model);
                match c.filter(|c| Some(c.model) == model) {
                    Some(c) => {
                        self.people.iter_mut().filter(|x| x.id == a[0]).for_each(|x| x.outfit = c.outfit);
                        r[0] = 1;
                    }
                    None => self.errors.push("clothes of someone else, or not there yet".into()),
                }
            }
            0x73D9_CF64_D856_1193 => {
                let n = self.clothes.len();
                self.clothes.retain(|c| c.id != a[0]);
                if self.clothes.len() == n {
                    self.errors.push("let go of clothes it does not hold".into());
                }
            }
            0x710E_F4BD_4C63_7E9D => {
                // The camera looks where the player does.
                let (me, to) = (self.player.unwrap_or_default(), v3(a[0], a[1]));
                let (s, c) = self.heading.sin_cos();
                let (x, y) = (to[0] - me[0], to[1] - me[1]);
                let (ahead, side) = (-s * x + c * y, c * x + s * y);
                let at = if ahead > 0.1 { [0.5 + 0.7 * side / ahead, 0.5 - 0.7 * (to[2] - me[2]) / ahead] } else { [-1.0; 2] };
                unsafe {
                    *(a[2] as *mut f32) = at[0];
                    *(a[3] as *mut f32) = at[1];
                }
                r[0] = 1;
            }
            FACED | TARGETED => {
                if a[0] != 0 {
                    self.errors.push("faced by another player".into());
                }
                if let Some(h) = self.faced.filter(|h| self.aims && self.faced_by == n && (*h == PLAYER || self.people.iter().any(|x| x.id == *h) || self.vehicles.iter().any(|v| v.id == *h))) {
                    unsafe { *(a[1] as *mut [u64; 2]) = [h, 0] };
                    r[0] = 1;
                }
            }
            0xA5AE_6BE6_FB06_821B => {
                self.next += 1;
                self.options.push(Choosable { id: self.next as i32, action: 0, text: 0, above: 0, shows: false, pressed: false, script: self.frame % 2, ring: 0, held: 0, filled: false });
                r[0] = self.next;
            }
            0x6406_DC4E_0B5A_3BAF | 0x6B5F_7DA7_4ACA_D48B | 0x6688_8BE4_3399_A986 | 0x8790_E747_CED6_6069 | 0x62CF_E87A_B90C_8339 | 0x2F2E_9D76_35DB_0AD7 | 0x5DD5_2746_0855_D969 => {
                let (known, key) = (self.texts.contains_key(&(a[1] as u32)), a[1] as u32);
                match self.options.iter_mut().find(|o| o.id == a[0] as i32) {
                    None => self.errors.push("made an option that does not exist".into()),
                    Some(o) if o.shows => self.errors.push("changed an option already on the screen".into()),
                    Some(o) => match n {
                        0x6B5F_7DA7_4ACA_D48B if OPTION_KEYS.contains(&key) || LINE_KEYS.contains(&key) => o.action = key,
                        0x8790_E747_CED6_6069 if (300..2000).contains(&key) => o.ring = key as i32,
                        0x62CF_E87A_B90C_8339 if known => o.text = key,
                        0x2F2E_9D76_35DB_0AD7 => o.above = a[1] as i32,
                        0x5DD5_2746_0855_D969 if o.action != 0 && o.text != 0 => o.shows = true,
                        0x6406_DC4E_0B5A_3BAF | 0x6688_8BE4_3399_A986 => {}
                        _ => self.errors.push(format!("option made the wrong way: {n:016X} {key:08X}")),
                    },
                }
            }
            0x22EA_7656_CB8B_9604 => r[0] = self.options.iter().any(|o| o.id == a[0] as i32) as u64,
            0xE2C0_533A_D878_339E => r[0] = self.options.iter().any(|o| o.id == a[0] as i32 && o.pressed) as u64,
            0xBF10_F9E8_1F09_A0F9 => r[0] = self.options.iter().any(|o| o.id == a[0] as i32 && o.filled) as u64,
            // Only the script that made it takes it away.
            0xB2EC_30A6_FF12_1772 => {
                let q = self.frame % 2;
                self.options.retain(|o| o.id != a[0] as i32 || o.script != q);
            }
            0x7F07_AEBC_A854_B5CF => r[0] = self.person(a[0], "in a gesture").is_some_and(|x| x.gesture) as u64,
            0xADDB_C5CF_0E3F_C5AC => {
                if let Some(x) = self.person(a[0], "way out of the gesture") {
                    x.leaves = true;
                }
            }
            0x834C_DF67_555C_B075 => {
                if let Some(x) = self.person(a[0], "cut") {
                    (x.gesture, x.task) = (false, Task::Still);
                }
            }
            0x03AC_94F6_EDA4_0B54 => r[0] = self.roads.iter().any(|(at, wide)| distance(*at, v3(a[0], a[1])) < *wide) as u64,
            0xEA19_D1F9_563A_A0E3 | 0xD592_7975_08A1_08A0 | 0x355B_131B_1FAD_3E4E if !self.vehicles.iter().any(|v| v.id == a[0]) => self.errors.push("seats of what is not a vehicle".into()),
            // The places outside of the vehicle too: its sides and its hood.
            0xEA19_D1F9_563A_A0E3 => r[0] = SEATS as u64 + 3,
            // Only the ones inside, the driver's too: the free ones or, when asked, all of them.
            0xD592_7975_08A1_08A0 => r[0] = (-1..SEATS).filter(|s| a[2] as u8 != 0 || !self.seat_taken(a[0], *s)).count() as u64,
            0x355B_131B_1FAD_3E4E => r[0] = !self.seat_taken(a[0], a[2] as i32) as u64,
            0x1394_30C3_F422_4726 => drop(self.person(a[0], "seat of the group")),
            0xB92F_6357_3DF1_AF55 => {
                let seat = a[5] as i32;
                if a[4] == 0 || !(-1..SEATS).contains(&seat) || !self.vehicles.iter().any(|v| v.id == a[2]) {
                    self.errors.push(format!("order to get in that the game ignores: {:?}", &a[..8]));
                }
                if let Some(x) = self.person(a[0], "get in") {
                    x.task = Task::Board(a[2], seat, a[7] & 0x80_0000 == 0);
                }
            }
            0x5B6F_41FD_2C24_319E => {
                if self.vehicle_of(a[0]) != Some(a[2]) {
                    self.errors.push("get out of a vehicle they are not in".into());
                }
                if let Some(x) = self.person(a[0], "get out") {
                    x.task = Task::Exit;
                }
            }
            0x04EB_943D_128B_FF80 => {
                if let Some(x) = self.person(a[0], "out of the group") {
                    x.grouped = false;
                }
            }
            0x42E6_5B68_B32C_7387 => {
                let id = unsafe { *(a[0] as *const u64) };
                let q = self.frame;
                if let Some(o) = self.objects.iter_mut().find(|o| o.id == id) {
                    if !o.taken || !MONEY.contains(&o.model) {
                        self.errors.push("took a thing of the streets which is not money".into());
                    }
                    o.vanishes_at = q + 2;
                    return true;
                }
                match self.person(id, "erase").map(|x| x.of_mod || x.marked == q) {
                    Some(true) => self.take_away(id),
                    Some(false) => self.errors.push("erased someone of the streets".into()),
                    None => {}
                }
            }
            0xE950_0D32_1E10_C3ED => {
                // It does not end a gesture: seen in the game, with people who stayed in the pose and did not follow.
                let up_at = if self.long_gestures { i32::MAX } else { self.frame + RISING };
                if let Some(x) = self.person(a[0], "stop") {
                    x.task = Task::Still;
                    if x.gesture && x.leaves {
                        x.up_at = x.up_at.min(up_at);
                    }
                }
            }
            0x8705_C177_A43B_B734 => {
                let to = v3(a[2], a[3]);
                if self.vehicles.iter().any(|v| v.class == 14 && distance(v.pos, to) < 3.0) {
                    self.errors.push("told to walk on the water, around a boat".into());
                }
                let from = self.person(a[0], "walk").map_or(to, |x| x.pos);
                if distance(from, to) > ON_FOOT {
                    self.errors.push(format!("told to go {:.0} m by any means: they take the first bus of the street", distance(from, to)));
                }
                if let Some(x) = self.person(a[0], "walk") {
                    x.task = Task::Walk(to, f(4));
                }
            }
            0x6780_E0C2_6C46_C5C8 => {
                if let Some(x) = self.person(a[0], "turn") {
                    // It takes the place of what they were doing, and once turned they do nothing.
                    x.task = if x.gesture { x.task } else { Task::Turn(f(2)) };
                }
            }
            0xEDD6_EAB0_ADB4_ABC9 => {
                if LEANING.contains(&(a[2] as u32)) {
                    self.errors.push(format!("gesture {:08X}, which leans on what is not there", a[2]));
                }
                if let Some(x) = self.person(a[0], "gesture") {
                    x.task = Task::Gesture(a[2] as u32);
                    (x.gesture, x.leaves, x.up_at) = (true, false, i32::MAX);
                }
            }
            0xD8B0_95E4_4463_1F88 => {
                if let Some(x) = self.person(a[0], "wander") {
                    x.task = Task::Wander;
                }
            }
            0xE2DA_35F4_6685_4298 => r[0] = if a[0] == PLAYER { self.player_car.is_some() } else { self.vehicle_of(a[0]).is_some() } as u64,
            0x41A5_51CE_C0BD_72F7 => {
                self.person(a[0], "hand");
                r[0] = if a[2] as u32 == joaat("PH_R_Hand") { 71 } else { u32::MAX as u64 };
            }
            0x54F8_6920_9464_42C7 => {
                if a[4] != 71 {
                    self.errors.push("held by another part of the body".into());
                }
                self.person(a[2], "holding");
                if let Some(o) = self.object(a[0], "in the hand") {
                    o.held_by = Some(a[2]);
                }
            }
            0x75BE_6635_49E3_7178 => {
                self.asked_floor += 1;
                if a[3] % 16 != 0 {
                    self.errors.push("pointer of the free floor not aligned to 16".into());
                }
                let p = v3(a[0], a[1]);
                unsafe { *(a[3] as *mut [f32; 4]) = [p[0].round(), p[1].round(), p[2], 0.0] };
                r[0] = !self.no_floor as u64;
            }
            0x34DB_CCAB_DC30_02B3 => {
                if a[2] % 16 != 0 || a[3] % 16 != 0 {
                    self.errors.push("pointer of the street not aligned to 16".into());
                }
                let p = v3(a[0], a[1]);
                unsafe {
                    *(a[2] as *mut [f32; 4]) = [p[0] + 9.0, p[1] - 7.0, p[2], 0.0];
                    *(a[3] as *mut f32) = 1.0;
                }
                r[0] = !self.no_floor as u64;
            }
            0xE5D1_5782_9F6B_52FE => r[0] = if a[0] == PLAYER { self.player_car } else { self.vehicle_of(a[0]) }.unwrap_or(0),
            0x5CE1_AA79_C886_F927 => {
                let (from, to) = (v3(a[0], a[1]), v3(a[2], a[3]));
                self.lines[0] += 1;
                let (map, things) = (a[4] & 1 != 0, a[4] & 16 != 0);
                let q = self.frame;
                let boxes = self.boxes.iter().filter(|b| a[4] & b.2 != 0).filter_map(|b| gets_into(b.0, b.1, from, to));
                let straight = self.faces.iter().filter(|_| map).filter_map(|w| stops_at(*w, from, to));
                self.stopped_by = self.doors.iter().filter(|d| d.is_here(q)).filter_map(|d| d.stops(from, to, things, map)).chain(straight).chain(boxes).min_by(|a, b| distance(a.0, from).total_cmp(&distance(b.0, from)));
                // The closest point of the line to each wall.
                self.look = self.stopped_by.is_some() || map && things && self.walls.iter().any(|(w, wide)| {
                    let (x, y) = (to[0] - from[0], to[1] - from[1]);
                    let k = (((w[0] - from[0]) * x + (w[1] - from[1]) * y) / (x * x + y * y).max(0.01)).clamp(0.0, 1.0);
                    (from[0] + x * k - w[0]).hypot(from[1] + y * k - w[1]) < *wide
                });
                r[0] = 5;
            }
            0xAEF7_04E2_1217_5383 => {
                if a[0] != 5 || a[2] % 16 != 0 || a[3] % 16 != 0 {
                    self.errors.push("the answer of the look goes to the wrong place".into());
                }
                unsafe {
                    *(a[1] as *mut i32) = self.look as i32;
                    if let Some((at, normal, id)) = self.stopped_by {
                        *(a[2] as *mut [f32; 4]) = [at[0], at[1], at[2], 0.0];
                        *(a[3] as *mut [f32; 4]) = [normal[0], normal[1], normal[2], 0.0];
                        *(a[4] as *mut [u64; 2]) = [id, 0];
                    }
                }
                r[0] = 2;
            }
            0x05D6_7639_D16B_E4A0 => r[0] = self.in_view(v3(a[0], a[1])) as u64,
            0x05CB_045D_D0DA_2651 => {}
            0xF845_3B7B_0E99_1B7B => {
                if a[2] != PLAYER {
                    self.person(a[2], "target");
                }
                if let Some(x) = self.person(a[0], "fight") {
                    x.task = Task::Fight(a[2]);
                    x.told += 1;
                }
            }
            0xF47C_F152_597E_83EE => {
                if let Some(h) = self.aimed {
                    unsafe { *(a[1] as *mut [u64; 2]) = [h, 0] };
                    r[0] = 1;
                }
            }
            0x32F8_0E5E_CB9E_97D7 => r[0] = if a[0] == PLAYER { self.player_shoots } else { { let q = self.frame; self.person(a[0], "is shooting").is_some_and(|x| x.shoots(q)) } } as u64,
            0x5649_5345_4749_5631 => {
                let gun = a[2] as u32;
                if !WEAPONS.iter().any(|w| w.hash == gun) {
                    self.errors.push(format!("gun that does not exist: {gun:08X}"));
                }
                if a[0] == PLAYER {
                    if !self.no_room_for_guns {
                        self.player_guns.push(gun);
                        r[0] = 1;
                    }
                } else if let Some(x) = self.person(a[0], "gun") {
                    x.guns.push(gun);
                    r[0] = 1;
                }
            }
            0x770B_D743_7213_4FD0 => r[0] = self.person(a[0], "has a gun").is_some_and(|x| x.guns.contains(&(a[2] as u32))) as u64,
            0xAB68_83F3_5209_6D4D => {}
            0x8F49_AC99_44BF_22DD => {
                let seat = a[2] as i32;
                let driver = self.vehicles.iter().find(|v| v.id == a[0]).and_then(|v| v.driver);
                let other = self.people.iter().find(|x| x.seat == Some((a[0], seat))).map(|x| x.id);
                r[0] = if seat < 0 { driver } else { other }.unwrap_or(0);
            }
            0xB9A1_D69F_41F0_839E | 0xB0DB_962C_3798_02EB | 0xF09D_8C86_4792_D64E | 0x2BD8_340A_7E06_12F6 => match self.vehicles.iter().find(|v| v.id == a[0]) {
                Some(v) => r[0] = match h {
                    0xB9A1_D69F_41F0_839E => v.class as u64,
                    0xB0DB_962C_3798_02EB => v.lock as u64,
                    0xF09D_8C86_4792_D64E => (v.health > 0) as u64,
                    _ => v.lights as u64,
                },
                None => self.errors.push("what is not a vehicle, taken for one".into()),
            },
            0xFBD0_3A3C_4E6A_0057 => drop(self.person(a[0], "drives well")),
            0xF9D9_1C49_03AB_A560 => {
                if a[0] == a[4] || a[2] == a[4] || !self.vehicles.iter().any(|v| v.id == a[4]) || f(6) < 20.0 || (a[7] as u32, a[8] as i32) != (786_468, 8) {
                    self.errors.push(format!("drives after nothing: {:?}", &a[..10]));
                }
                match self.vehicles.iter_mut().find(|v| v.id == a[2]) {
                    Some(v) if v.driver == Some(a[0]) => v.after = Some(a[4]),
                    _ => self.errors.push("told to drive without being at the wheel".into()),
                }
            }
            0x61E3_F9C2_08A4_F29D if a[4] as i32 >= 0 => {
                let (vehicle, seat) = (a[2], a[4] as i32);
                if self.seat_taken(vehicle, seat) {
                    self.errors.push("two people in the same seat".into());
                }
                let at = self.person(a[0], "in the seat").map_or([0.0; 3], |x| x.pos);
                if self.in_view(at) {
                    self.errors.push("put in the seat in front of the player".into());
                }
                if let Some(x) = self.person(a[0], "in the seat") {
                    (x.seat, x.task, x.gesture) = (Some((vehicle, seat)), Task::Still, false);
                }
            }
            0x61E3_F9C2_08A4_F29D => {
                self.person(a[0], "at the wheel");
                match self.vehicles.iter_mut().find(|v| v.id == a[2]) {
                    Some(v) => v.driver = Some(a[0]),
                    None => self.errors.push("at the wheel of nothing".into()),
                }
            }
            0x62CC_82FF_B7FE_BD6A => {
                if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == a[2]) {
                    v.drives = true;
                }
                // Driving takes the place of what they were doing.
                if let Some(x) = self.person(a[0], "drives") {
                    x.task = Task::Still;
                }
            }
            0x1DC2_B631_B009_8B0A => match self.icons.iter_mut().find(|i| i.id == a[0] as i32) {
                Some(i) => i.pos = v3(a[1], a[2]),
                None => self.errors.push("moved an icon that does not exist".into()),
            },
            0x84D0_5DA8_2C78_BBE9 => match self.icons.iter().find(|i| i.id == a[0] as i32) {
                Some(_) => {}
                None => self.errors.push("size of an icon that does not exist".into()),
            },
            0x5649_5345_5355_4231 => self.subtitles.push(text(a[0] as *const i8)),
            0x5649_5345_4F42_4A31 => {
                self.next += 1;
                self.objectives.push((self.next as u32, text(a[0] as *const i8)));
                r[0] = self.next;
            }
            0x5649_5345_4F42_4A30 => {
                let n = self.objectives.len();
                self.objectives.retain(|o| o.0 != a[0] as u32);
                if self.objectives.len() == n {
                    self.errors.push("took away an objective that does not exist".into());
                }
            }
            0x5649_5345_534D_5330..=0x5649_5345_534D_5333 | 0x5649_5345_5048_4E31 if !self.contacts.contains_key(&(a[0] as u32)) => self.errors.push(format!("message to nobody: {}", a[0])),
            0x5649_5345_534D_5330 => self.messages.clear(),
            0x5649_5345_534D_5331 => {
                let t = text(a[1] as *const i8);
                if t.is_empty() || t.len() > 255 {
                    self.errors.push(format!("message the phone refuses: {t:?}"));
                }
                // Seen in the game: the first message makes the conversation, that begins without answers.
                if self.messages.is_empty() {
                    self.answers.clear();
                }
                self.messages.push((t, a[2] == 1));
                r[0] = 1;
            }
            0x5649_5345_534D_5332 => {
                self.answers = text(a[1] as *const i8).lines().map(String::from).collect();
                r[0] = self.answers.len() as u64;
            }
            0x5649_5345_534D_5333 if a[1] as i32 == -2 => r[0] = 0,
            0x5649_5345_534D_5333 => {
                r[0] = match self.chosen.take() {
                    Some(n) => {
                        self.answers.clear();
                        n as u64
                    }
                    None => -1i32 as u32 as u64,
                }
            }
            0x5649_5345_5048_4E31 => {
                self.rings.push((text(a[1] as *const i8), text(a[3] as *const i8)));
                r[0] = 1;
            }
            _ => return false,
        }
        true
    }

    fn turn_world(&mut self, q: i32) {
        let born: Vec<_> = self.births.iter().filter(|b| b.0 <= q).copied().collect();
        self.births.retain(|b| b.0 > q);
        for (_, model, [x, y, z], heading, vehicle) in born {
            if vehicle {
                self.next += 1;
                self.vehicles.push(Vehicle { id: 2 * PEOPLE + self.next, model, pos: [x + 0.1, y, z], health: 1000, driver: None, drives: false, after: None, class: 1, lock: 1, lights: false, stolen: true, owned: false, awake: false });
            } else {
                self.add_person(model, [x + 0.1, y - 0.1, z], heading, true);
            }
        }
        // Whoever left the game is at no wheel anymore.
        for v in &mut self.vehicles {
            if v.driver.is_some_and(|d| d != PLAYER && !self.people.iter().any(|x| x.id == d)) {
                (v.driver, v.after, v.drives) = (None, None, false);
            }
        }
        self.sat = if self.player_car.is_some() { self.sat + 1 } else { 0 };
        // The vehicle of the player goes where they go.
        if let (Some(car), Some(p)) = (self.player_car, self.player) {
            self.vehicles.iter_mut().filter(|v| v.id == car).for_each(|v| v.pos = p);
        }
        let cars: HashMap<u64, V3> = self.vehicles.iter().map(|v| (v.id, v.pos)).collect();
        let mut taken: Vec<(u64, i32)> = self.people.iter().filter_map(|x| x.seat).chain(self.vehicles.iter().filter(|v| v.driver.is_some()).map(|v| (v.id, -1))).collect();
        let wheels: HashMap<u64, u64> = self.vehicles.iter().filter_map(|v| Some((v.driver?, v.id))).collect();
        // Who the group of the game puts in the seat of another.
        let mut pulls: Vec<(u64, u64, i32)> = Vec::new();
        let where_is: HashMap<u64, V3> = self.people.iter().map(|x| (x.id, x.pos)).chain(self.player.map(|p| (PLAYER, p))).collect();
        let mut hits: Vec<(u64, i32)> = Vec::new();
        self.turn_doors(q);
        self.held_by = self.held_by.filter(|h| self.people.iter().any(|x| x.id == *h && x.health > 0));
        for x in &mut self.people {
            if x.health <= 0 {
                continue;
            }
            x.gesture &= x.up_at > q;
            if x.gesture {
                continue;
            }
            if let Some(at) = x.seat.and_then(|s| cars.get(&s.0)) {
                x.pos = *at;
                if let Task::Fight(who) = x.task {
                    if !x.leaves_car && q % 30 == 0 && !x.holds_fire && where_is.get(&who).is_some_and(|p| distance(*p, *at) < 40.0) {
                        hits.push((who, self.damage[(x.side == PLAYER_SIDE) as usize]));
                    }
                }
                if x.task == Task::Exit || x.leaves_car && matches!(x.task, Task::Fight(_)) {
                    (x.seat, x.task) = (None, Task::Still);
                    x.pos[0] += 2.0;
                }
                continue;
            }
            if let Some((car, at)) = wheels.get(&x.id).and_then(|car| Some((*car, *cars.get(car)?))) {
                x.pos = at;
                if x.task == Task::Exit || x.leaves_car && matches!(x.task, Task::Fight(_)) {
                    x.task = Task::Still;
                    x.pos[0] += 2.0;
                    self.vehicles.iter_mut().filter(|v| v.id == car).for_each(|v| (v.driver, v.after) = (None, None));
                }
                continue;
            }
            if let Task::Turn(to) = x.task {
                let left = (to - x.heading).sin().atan2((to - x.heading).cos());
                x.heading += left.clamp(-0.1, 0.1);
                if left.abs() < 0.1 {
                    (x.heading, x.task) = (to, Task::Still);
                }
            }
            // Who is too far from the leader leaves the group.
            x.grouped &= where_is.get(&PLAYER).is_some_and(|p| distance(*p, x.pos) < self.group_reach);
            let (sin, cos) = self.car_turn.sin_cos();
            // Meters to the right of the middle of a vehicle.
            let across = |at: V3, p: V3| (p[0] - at[0]) * cos + (p[1] - at[1]) * sin;
            if let Task::Board(car, seat, pulls_out) = x.task {
                // Seen in the game: from the other side they go for the closest door, and through the seat next to theirs. Whoever
                // is in it is pulled out, even the player at the wheel; told not to, they stay in front of that door for good.
                let wrong = |at: V3| across(at, x.pos) * if seat % 2 == 0 { 1.0 } else { -1.0 } < 0.0;
                let next = if seat == 0 { -1 } else { seat - 1 + 2 * (seat % 2) };
                let somebody = seat >= 0 && taken.contains(&(car, next)) && cars.get(&car).is_some_and(|at| wrong(*at));
                if somebody && pulls_out && cars.get(&car).is_some_and(|at| distance(*at, x.pos) < 3.0) {
                    self.errors.push(format!("pulled whoever was in the seat {next} out of the vehicle"));
                }
                if !somebody && cars.get(&car).is_some_and(|at| distance(*at, x.pos) < 3.0) {
                    if taken.contains(&(car, seat)) {
                        self.errors.push("two people in the same seat".into());
                    }
                    taken.push((car, seat));
                    (x.seat, x.task) = (Some((car, seat)).filter(|s| s.1 >= 0), Task::Still);
                    if seat < 0 {
                        self.vehicles.iter_mut().filter(|v| v.id == car).for_each(|v| v.driver = Some(x.id));
                    }
                    continue;
                }
            }
            if let Some(car) = self.player_car.filter(|c| x.grouped && x.task == Task::Still && self.sat > 30 && cars.get(c).is_some_and(|at| distance(*at, x.pos) < 4.0)) {
                let seat = (0..SEATS).find(|s| !taken.contains(&(car, *s))).unwrap_or(0);
                taken.push((car, seat));
                pulls.push((x.id, car, seat));
                continue;
            }
            let (to, speed, stops) = match x.task {
                Task::RunTo(..) if self.no_way => (None, 0.0, 0.0),
                Task::RunTo(who, pace) => (where_is.get(&who).or(cars.get(&who)).copied(), 1.6 * pace, 4.0),
                Task::Straight(to, pace) => (Some(to), 1.6 * pace, 0.3),
                Task::Walk(to, _) if self.leaning.iter().any(|(car, side)| cars.get(car).is_some_and(|at| distance(*at, to) < 3.0 && across(*at, to) * side > 0.0)) => (None, 0.0, 0.0),
                Task::Board(car, ..) => (cars.get(&car).copied(), 3.2, 1.0),
                Task::Walk(to, pace) => (Some(to), 1.6 * pace, 0.3),
                Task::Fight(who) => (where_is.get(&who).copied(), 4.0, 12.0),
                // Pulled to this far from who they aim at, and no further away.
                Task::Cover(who) => (where_is.get(&who).copied(), 1.6, x.far),
                Task::CoverFrom(to, _) => (Some(to), 1.6, 0.3),
                Task::Stand | Task::Turn(_) => (None, 0.0, 0.0),
                Task::Flee => (where_is.get(&PLAYER).map(|p| [2.0 * x.pos[0] - p[0], 2.0 * x.pos[1] - p[1], x.pos[2]]), 5.0, 0.0),
                _ if x.grouped && self.group_walks => (where_is.get(&PLAYER).copied(), 5.0, 3.0),
                _ => (None, 0.0, 0.0),
            };
            if let Some(to) = to {
                let d = (to[0] - x.pos[0]).hypot(to[1] - x.pos[1]);
                if d > stops {
                    let step = (speed / 30.0).min(d);
                    x.pos = [x.pos[0] + (to[0] - x.pos[0]) / d * step, x.pos[1] + (to[1] - x.pos[1]) / d * step, to[2]];
                }
                if d <= stops && matches!(x.task, Task::CoverFrom(..)) {
                    x.task = Task::Still;
                }
                if let Task::Fight(who) = x.task {
                    if d < 40.0 && q % 30 == 0 && !x.holds_fire {
                        hits.push((who, self.damage[(x.side == PLAYER_SIDE) as usize]));
                    }
                }
            }
        }
        for (who, car, seat) in pulls {
            for x in &mut self.people {
                if x.id == who {
                    x.seat = Some((car, seat));
                } else if x.seat == Some((car, seat)) {
                    x.seat = None;
                    x.pos[0] += 2.0;
                }
            }
        }
        for (who, n) in hits {
            if who == PLAYER {
                self.player_health -= n;
            } else if let Some(x) = self.people.iter_mut().find(|x| x.id == who) {
                x.health -= n;
            }
        }
        for v in self.vehicles.iter_mut().filter(|v| v.driver.is_some() && v.health > 0) {
            let Some(to) = v.after.and_then(|t| cars.get(&t)).copied() else { continue };
            let d = distance(to, v.pos);
            if d > 7.0 {
                let k = (35.0 / 30.0 / d).min(1.0);
                v.pos = [0, 1, 2].map(|i| v.pos[i] + (to[i] - v.pos[i]) * k);
            }
        }
        for v in self.vehicles.iter_mut().filter(|v| v.drives && !self.gates) {
            v.pos[0] += 14.0 / 30.0;
            let (driver, pos) = (v.driver, v.pos);
            if let Some(x) = self.people.iter_mut().find(|x| Some(x.id) == driver) {
                x.pos = pos;
            }
        }
        let where_is: HashMap<u64, V3> = self.people.iter().map(|x| (x.id, x.pos)).collect();
        for (on, pos) in self.dots.iter_mut().map(|b| (b.on, &mut b.pos)) {
            if let Some(p) = on.and_then(|h| where_is.get(&h)) {
                *pos = *p;
            }
        }
        for o in &mut self.objects {
            if let Some(p) = o.held_by.and_then(|h| where_is.get(&h)) {
                o.pos = [p[0] + 0.3, p[1], p[2] - 0.3];
            }
        }
    }
}

impl Game {
    /// Doors move by themselves: the game closes them some seconds after the last one who opened them, and makes them again,
    /// as they were, every time their area is loaded.
    fn turn_doors(&mut self, q: i32) {
        let people: Vec<V3> = self.people.iter().filter(|x| x.health > 0).map(|x| x.pos).chain(self.player).collect();
        for d in &mut self.doors {
            if self.player.is_none_or(|p| distance(p, d.pos) > 60.0) {
                d.here_at = None;
                continue;
            }
            if d.here_at.is_none() {
                (d.here_at, d.locked, d.stuck, d.open, d.wants) = (Some(q + 10), d.was_locked, d.was_stuck, 0.0, 0.0);
                (d.stays_open, d.open) = (d.was_open, d.was_open as i32 as f32);
                d.id += 1;
            }
            if q >= d.until {
                d.wants = d.stays_open as i32 as f32;
            }
            // Nobody pushes a garage, and a common door that is not locked opens for who walks into it.
            if !d.locked && d.width.abs() < 2.2 && people.iter().any(|p| distance(*p, d.middle()) < 0.7) {
                (d.wants, d.until) = (1.0, q + 150);
            }
            let (middle, step) = (d.middle(), 1.0 / 75.0);
            if d.wants > d.open || !people.iter().any(|p| distance(*p, middle) < 0.6) {
                d.open += (d.wants - d.open).clamp(-step, step);
            }
        }
    }

    /// The phone object comes with the open screen and goes away a little after it closes.
    fn turn_phone(&mut self, q: i32) {
        if !self.phone {
            self.back_on_pad = 0;
            self.opened_since = None;
            self.lost = false;
        } else if self.opened_since.is_none() {
            self.opened_since = Some(q);
        }
        let arrived = self.opened_since.is_some_and(|d| q - d >= self.manner.arrives);
        if arrived && self.player.is_some() && !self.manner.no_object && self.hand.as_ref().is_none_or(|m| m.vanishes_at <= q) {
            self.next += 1;
            self.hand = Some(Phone { id: self.next + 500_000, pos: [0.0; 3], screen: GAME_SCREEN, vanishes_at: i32::MAX });
        }
        let (opened, no_object) = (self.phone, self.manner.no_object);
        if let Some(m) = &mut self.hand {
            if let Some([x, y, z]) = self.player {
                m.pos = [x + 0.2, y + 0.3, z + 0.3];
            }
            // Without the player there is no hand to hold it.
            if opened && !no_object && self.player.is_some() {
                m.vanishes_at = i32::MAX;
            } else if m.vanishes_at == i32::MAX {
                m.vanishes_at = q + 12;
            }
        }
        self.hand.take_if(|m| m.vanishes_at <= q);
    }

    /// What the mod drew on its screen in this frame becomes what it shows. Without a drawing, it stays as it was.
    fn turn_panel(&mut self) {
        let strips = std::mem::take(&mut self.in_panel);
        let on_phone = self.hand.as_ref().is_some_and(|m| m.screen == MOD_SCREEN);
        let Some(k) = &mut self.panel else { return };
        if on_phone {
            k.seen_at = self.frame;
        }
        if strips.is_empty() {
            return;
        }
        // First the plain color, under the whole glass; over it the halves, from top to bottom: a hole would show what was
        // in memory.
        let is_under = |d: &(u64, [f32; 4])| d.1 == [0.0, 0.0, 1.0, 1.0];
        if !is_under(&strips[0]) || strips.iter().filter(|d| is_under(d)).count() != 1 {
            self.errors.push(format!("the glass without its color first: {strips:?}"));
        }
        let strips: Vec<_> = strips.into_iter().filter(|d| !is_under(d)).collect();
        let covered = strips.iter().fold(0.0f32, |until, (_, [x, y, w, h])| if *x <= 0.0 && *w >= 1.0 && *y <= until + 1e-5 { until.max(y + h) } else { until });
        if covered < 0.9999 {
            self.errors.push(format!("the glass was only covered down to {covered}: {strips:?}"));
        }
        (k.draws, k.painted_at) = (k.draws + 1, self.frame);
        k.shows = strips.iter().map(|d| d.0).collect();
    }

    /// In the last whole frame: how many images on the screen, outside the phone.
    fn loose(&self) -> usize {
        self.draws_before.len()
    }
    /// And what the phone glass shows of the mod, layer by layer; empty with the game's screen on it.
    fn seen(&self) -> Vec<u64> {
        let of_mod = self.hand.as_ref().is_some_and(|m| m.screen == MOD_SCREEN);
        self.panel.as_ref().filter(|_| of_mod).map_or(vec![], |k| k.shows.clone())
    }
    fn on_glass(&self) -> usize {
        self.seen().len()
    }

    fn held(&self) -> [i32; 3] {
        [OPEN, LEAVE, REMINDERS].map(|t| self.locks.get(&t).copied().unwrap_or(0))
    }

    /// With the app closed and its icon highlighted on the phone, Accept is the mod's: that lock, and no other.
    fn waits_on_icon(&self) -> bool {
        self.phone && self.highlight == APP && self.held() == [1, 0, 0]
    }
    /// What was left stuck with the phone still open on ViceCrew's icon.
    fn leftovers_on_icon(&self) -> Vec<String> {
        assert!(self.waits_on_icon(), "{:?}", self.held());
        self.leftovers().into_iter().filter(|s| !s.starts_with("lock E15DE0A1")).collect()
    }
    /// Nothing of the mod was left stuck in the game.
    fn leftovers(&self) -> Vec<String> {
        let mut v = Vec::new();
        v.extend(self.locks.iter().filter(|t| *t.1 != 0).map(|t| format!("lock {:08X}: {}", t.0, t.1)));
        v.extend((self.about != 0).then(|| "the app still owns the phone screen".to_string()));
        let held = self.hand.as_ref().is_some_and(|m| m.screen != GAME_SCREEN);
        v.extend(held.then(|| "the phone still shows the mod's screen".to_string()));
        let pressed = self.taps.iter().map(|t| if t.1 { 1 } else { -1 }).sum::<i32>();
        v.extend((pressed != 0).then(|| format!("stuck key: {:?}", self.taps)));
        let strangers = STRANGER.iter().filter(|k| self.overridden.contains_key(k)).count();
        v.extend((strangers > 0 && !self.aims).then(|| "every stranger has the name of someone of the gang".to_string()));
        v.extend(self.camera.map(|c| format!("camera {c:?}")));
        v.extend(self.no_body.then(|| "the player is not drawn".to_string()));
        // The lines of a door show for who is at it.
        let at_door = self.doors.iter().any(|d| self.player.is_some_and(|p| distance(p, d.middle()) < 2.6 + d.width.abs() / 2.0));
        let odd = |o: &Choosable| !(at_door && LINE_KEYS.contains(&o.action));
        v.extend((self.options.iter().any(odd) && !self.aims).then(|| format!("options: {:?}", self.options)));
        v
    }
}

fn j(ctx: *mut c_void) -> &'static mut Game {
    unsafe { &mut *(ctx as *mut Game) }
}

extern "C" fn log(ctx: *mut c_void, _: i32, v: View) {
    let t = unsafe { std::slice::from_raw_parts(v.datum, v.size) };
    j(ctx).log_text.push(String::from_utf8(t.to_vec()).unwrap_or_else(|_| "NOT UTF-8".into()));
}
extern "C" fn reg(_: *mut c_void, _: Tick, _: *mut c_void, _: *mut Handle) -> i32 { 0 }
extern "C" fn without(_: *mut c_void, _: Handle) -> i32 { 0 }
extern "C" fn cap(_: *mut c_void, _: View, _: *mut i32) -> i32 { 0 }
extern "C" fn native(ctx: *mut c_void, h: u64, c: *mut NativeCall) -> i32 {
    let c = unsafe { &mut *c };
    if c.size as usize != std::mem::size_of::<NativeCall>() || c.flags != 0 || c.how_many > 32 {
        return 1;
    }
    j(ctx).native(h, c)
}
extern "C" fn event(ctx: *mut c_void, _: i32, t: *const i8, c: *const i8, _: u64, _: f32, _: *const *const i8, _: u32, _: *mut u32) -> i32 {
    j(ctx).events.push((text(t), text(c)));
    0
}
extern "C" fn app_add(ctx: *mut c_void, _: *const i8, _: *const i8, icon: u64, who: *mut u32) -> i32 {
    if !j(ctx).images.contains_key(&icon) {
        j(ctx).errors.push("app without an icon".into());
    }
    j(ctx).app = APP;
    unsafe { *who = APP };
    7
}
extern "C" fn home_screen(ctx: *mut c_void, s: *mut HomeScreen) -> i32 {
    let (s, game) = (unsafe { &mut *s }, j(ctx));
    if s.size != 128 {
        game.errors.push(format!("home screen of {} bytes", s.size));
        return 1;
    }
    let is_open = game.phone && !game.lost;
    (s.is_open, s.fills) = (is_open as u32, game.fills);
    let known = if game.says_late { game.known_before } else { game.known };
    (s.tile, s.slot) = if is_open && known != 0 { (known, game.slot(known)) } else { (0, -1) };
    0
}
extern "C" fn opened(ctx: *mut c_void, n: *mut i32) -> i32 { unsafe { *n = (j(ctx).phone && !j(ctx).lost) as i32 }; 0 }
extern "C" fn icons_of_home(ctx: *mut c_void, g: *mut PhoneGrid) -> i32 {
    let (g, game) = (unsafe { &mut *g }, j(ctx));
    if !game.phone || game.lost {
        return 7;
    }
    g.count = game.icons_here() as u32;
    for (i, t) in g.tiles[..g.count as usize].iter_mut().enumerate() {
        t.app = game.icon(i as i32);
    }
    0
}
extern "C" fn pages_of_home(ctx: *mut c_void, s: *mut PhonePage) -> i32 {
    let (s, game) = (unsafe { &mut *s }, j(ctx));
    if !game.phone || game.lost {
        return 7;
    }
    (s.page, s.pages) = (game.page, game.pages);
    0
}
extern "C" fn glass(_: *mut c_void, x: *mut f32, y: *mut f32, w: *mut f32, h: *mut f32) -> i32 {
    unsafe { (*x, *y, *w, *h) = (0.775, 0.445, 0.175, 0.485) };
    0
}
extern "C" fn app_poll(ctx: *mut c_void, who: u32, did_open: *mut u32) -> i32 {
    let l = std::mem::take(&mut j(ctx).launched);
    unsafe { *did_open = if l { who } else { 0 } };
    0
}
extern "C" fn save_get(ctx: *mut c_void, name: *const i8, g: *mut u64, to: *mut u8, fits: u32, size: *mut u32, has: *mut i32) -> i32 {
    let game = j(ctx);
    let blank = Vec::new();
    let d = game.saves.get(&text(name)).unwrap_or(&blank);
    if d.len() > fits as usize {
        return 5;
    }
    unsafe {
        *g = game.generation;
        std::ptr::copy_nonoverlapping(d.as_ptr(), to, d.len());
        *size = d.len() as u32;
        *has = if game.present < 0 || text(name) == game.failed_name { -1 } else { !d.is_empty() as i32 };
    }
    0
}
extern "C" fn save_set(ctx: *mut c_void, name: *const i8, g: u64, from: *const u8, size: u32) -> i32 {
    let game = j(ctx);
    if g != game.generation || game.present < 0 {
        game.errors.push("wrote to a save that is not the current one".into());
        return 6;
    }
    if size > 4096 {
        game.errors.push("save too large".into());
        return 1;
    }
    game.saves.insert(text(name), unsafe { std::slice::from_raw_parts(from, size as usize) }.to_vec());
    0
}
fn content(px: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    px.hash(&mut h);
    h.finish()
}
extern "C" fn image(ctx: *mut c_void, name: *const i8, w: u32, h: u32, px: *const u8, n: usize, k: *mut u64) -> i32 {
    if n != (w * h * 4) as usize || px.is_null() {
        j(ctx).errors.push("image size".into());
        return 1;
    }
    let c = mm3_64(&text(name));
    let game = j(ctx);
    game.deliveries += 1;
    game.all_deliveries += 1;
    let (full, q) = (game.images.len() + game.other_images >= 64, game.frame);
    match game.images.get(&c) {
        None if full => return 5,
        Some((.., last_seen)) if *last_seen > 0 && q - *last_seen <= 2 => game.errors.push(format!("swapped image {} that was on the screen in frame {last_seen}, now it is {q}", text(name))),
        _ => {}
    }
    game.images.insert(c, (w as usize, h as usize, 0));
    game.contents.insert(c, content(unsafe { std::slice::from_raw_parts(px, n) }));
    unsafe { *k = c };
    0
}
extern "C" fn picture_ask(ctx: *mut c_void, key: u64, loaded: *mut i32) -> i32 {
    let game = j(ctx);
    if !has_picture(key) {
        game.errors.push(format!("picture {key:016X}, which the game does not have"));
        return 6;
    }
    if !game.pictures.contains_key(&key) && game.pictures.len() + game.other_pictures >= 32 {
        return 5;
    }
    let q = game.frame;
    let since = *game.pictures.entry(key).or_insert(q);
    unsafe { *loaded = (q > since) as i32 };
    0
}
extern "C" fn picture_free(ctx: *mut c_void, key: u64) -> i32 {
    let game = j(ctx);
    if game.drawn.iter().chain(&game.drawn_before).any(|d| d.0 == key) {
        game.errors.push(format!("gave back the picture {key:016X} while it was on the screen"));
    }
    if game.pictures.remove(&key).is_some() { 0 } else { 6 }
}
extern "C" fn map_figure(ctx: *mut c_void, f: *const MapFigure, which: *mut u32) -> i32 {
    let (f, game) = (unsafe { &*f }, j(ctx));
    if game.map_refuses > 0 {
        game.map_refuses -= 1;
        return 7;
    }
    let valid = (f.size, f.signs, f.w, f.h, f.fitting) == (104, 0, 128, 128, 0) && [1, 2].contains(&f.shape) && f.file.is_null() && !f.px.is_null()
        && f.mask.iter().all(|m| m.is_null()) && (f.mask_sides, f.old, f.version.is_null()) == ([0; 2], [0; 2], true);
    if !valid || text(f.name).is_empty() {
        game.errors.push("map figure VISE refuses".into());
        return 1;
    }
    game.on_map[0] += 1;
    unsafe { *which = if f.shape == 1 { MAP_FIGURE } else { GANG_FIGURE } };
    0
}
extern "C" fn map_swap(ctx: *mut c_void, own: u32, figure: u32) -> i32 {
    let game = j(ctx);
    if own != LOCALS_SPRITE && FACTIONS.iter().all(|f| f.sprite != own) || ![0, GANG_FIGURE].contains(&figure) {
        game.errors.push(format!("{figure:08X} in the place of the figure {own:08X}"));
        return 1;
    }
    if figure == 0 { game.swaps.remove(&own) } else { game.swaps.insert(own, figure) };
    0
}
/// The functions of the game with one of the mod in front of them, and what they are when nothing changes.
extern "C" fn game_words(out: *mut u64, _: u32, key: u32, _: *const u8, _: *mut c_void, two: *mut c_void) {
    unsafe { *out = key as u64 | (!two.is_null() as u64) << 32 };
}
extern "C" fn game_told(field: u64) {
    TOLD.with_borrow_mut(|t| t.push(field));
}
#[repr(C)]
struct HookOrder {
    size: u32,
    flags: u32,
    target: u64,
    detour: usize,
    original: *mut usize,
    expected: *const u8,
    how_many: u32,
    reserved: u32,
}
extern "C" fn hook(ctx: *mut c_void, h: *const HookOrder, _: *mut Handle) -> i32 {
    let h = unsafe { &*h };
    let start = unsafe { std::slice::from_raw_parts(h.expected, h.how_many as usize) };
    let (own, first) = match h.target {
        0x175_93E0 => (game_words as *const () as usize, [0x41, 0x57, 0x41]),
        0x151_7F10 => (game_told as *const () as usize, [0x56, 0x57, 0x53]),
        _ => return 1,
    };
    if h.size != 48 || h.flags != 0 || h.reserved != 0 || h.how_many < 10 || start[..3] != first {
        j(ctx).errors.push(format!("hook VISE refuses at {:X}", h.target));
        return 1;
    }
    unsafe { *h.original = own };
    j(ctx).hooks.insert(h.target, h.detour);
    0
}
extern "C" fn map_style(ctx: *mut c_void, e: *const MapStyle, which: *mut u32) -> i32 {
    let (e, game) = (unsafe { &*e }, j(ctx));
    if (e.size, e.signs, e.parent_style, e.figure) == (40, 3, joaat("BLIP_STYLE_OBJECTIVE"), 0) && e.colors == [0xC8_102E; 2] {
        unsafe { *which = ENEMY_STYLE };
        return 0;
    }
    if let Some(job) = Job::ALL.into_iter().find(|j| e.colors == [vicecrew::marks::color_of(*j); 2]) {
        if (e.size, e.signs, e.parent_style, e.figure) == (40, 3, joaat("BLIP_STYLE_OBJECTIVE"), 0) {
            unsafe { *which = style_of(job) };
            return 0;
        }
    }
    if e.figure == GANG_FIGURE && (e.size, e.signs, e.colors[0]) == (40, 2, 0) && COLORS.iter().any(|c| c.2 == e.parent_style) && !text(e.name).is_empty() {
        game.on_map[2] += 1;
        unsafe { *which = TURF_STYLE + e.colors[1] };
        return 0;
    }
    if (e.size, e.signs, e.parent_style, e.figure) != (40, 2, joaat("BLIP_STYLE_SAFEHOUSE"), MAP_FIGURE) || text(e.name).is_empty() || e.colors[0] != 0
        || !(1..=0xFF_FFFF).contains(&e.colors[1])
    {
        game.errors.push(format!("map style: {:08X} with figure {:08X}", e.parent_style, e.figure));
        return 1;
    }
    game.on_map[1] += 1;
    unsafe { *which = MAP_STYLE + e.colors[1] };
    0
}
extern "C" fn text_key(ctx: *mut c_void, t: *const i8, which: *mut u32) -> i32 {
    let (t, game) = (text(t), j(ctx));
    let n = (0..).map(|i| FREE_TEXT + i).find(|n| game.texts.get(n).is_none_or(|old| *old == t)).unwrap();
    game.texts.insert(n, t);
    unsafe { *which = n };
    0
}
extern "C" fn overrides_text(ctx: *mut c_void, key_hash: u32, t: *const i8) -> i32 {
    let t = text(t);
    if t.is_empty() || t.len() > 255 || t.chars().any(char::is_control) {
        j(ctx).errors.push(format!("text VISE refuses: {t:?}"));
        return 1;
    }
    j(ctx).overridden.insert(key_hash, t);
    0
}
extern "C" fn restores_text(ctx: *mut c_void, key_hash: u32) -> i32 {
    if j(ctx).overridden.remove(&key_hash).is_some() { 0 } else { 6 }
}
extern "C" fn about(ctx: *mut c_void, _: u32, yes: i32, _: *const i8) -> i32 {
    if yes != 0 && !j(ctx).phone {
        return 7;
    }
    j(ctx).about = yes;
    0
}
extern "C" fn lock(ctx: *mut c_void, which: u32, yes: i32) -> i32 {
    let n = j(ctx).locks.entry(which).or_default();
    if yes == 0 && *n == 0 {
        return 6;
    }
    *n += if yes != 0 { 1 } else { -1 };
    0
}
extern "C" fn held_back(ctx: *mut c_void, which: u32, n: *mut u32) -> i32 {
    if j(ctx).locks.get(&which).is_none_or(|n| *n == 0) {
        return 6;
    }
    unsafe { *n = j(ctx).held_back.remove(&which).unwrap_or(0) };
    0
}
extern "C" fn point(ctx: *mut c_void, _: u32, yes: i32) -> i32 { j(ctx).point = yes != 0; 0 }

extern "C" fn contact_add(ctx: *mut c_void, who: u32, name: *const i8, more: *const ContactMore, out: *mut u32) -> i32 {
    let game = j(ctx);
    if game.no_contacts {
        return 7;
    }
    let more = unsafe { &*more };
    let (under, picture) = (more.under, more.picture);
    if more.size != 40 || more.how_many != 0 || more.rings != 0 {
        game.errors.push("contact with the wrong details".into());
    }
    if text(name).is_empty() || text(name).len() > 63 || !game.images.contains_key(&picture) || who != 0 && !game.contacts.contains_key(&who) {
        game.errors.push(format!("contact {who} the phone refuses: {:?}", text(name)));
        return 1;
    }
    let n = if who == 0 { 900 + game.contacts.len() as u32 } else { who };
    game.contacts.insert(n, (text(name), text(under)));
    unsafe { *out = n };
    0
}
extern "C" fn contact_remove(ctx: *mut c_void, who: u32) -> i32 {
    if j(ctx).contacts.remove(&who).is_none() {
        j(ctx).errors.push("removed a contact that does not exist".into());
    }
    0
}
extern "C" fn mission_flag(ctx: *mut c_void, on: *mut i32) -> i32 {
    unsafe { *on = j(ctx).mission as i32 };
    0
}

fn ui_table(t: &mut UiTable) -> bool {
    use vicecrew::bridge::screen::*;
    t.size = std::mem::size_of::<UiTable>() as u32;
    t.ctx = GAME.get() as *mut c_void;
    for (i, f) in [
        (NOTICE_SHOW, event as *const () as usize), (PHONE_APP_ADD, app_add as *const () as usize), (PHONE_IS_OPEN, opened as *const () as usize),
        (PHONE_SCREEN_RECT, glass as *const () as usize), (PHONE_APP_POLL, app_poll as *const () as usize), (SAVE_DATA_GET, save_get as *const () as usize),
        (SAVE_DATA_SET, save_set as *const () as usize), (TEXT_OVERRIDE, overrides_text as *const () as usize), (TEXT_CLEAR, restores_text as *const () as usize),
        (PHONE_SELECT_POLL, held_back as *const () as usize), (PICTURE_RGBA, image as *const () as usize), (PHONE_OVERLAY_SET, about as *const () as usize),
        (PHONE_SCREEN_STATE, home_screen as *const () as usize), (PHONE_GRID_SNAPSHOT, icons_of_home as *const () as usize), (PHONE_HOME_APPS, pages_of_home as *const () as usize),
        (PHONE_SELECT_WATCH, lock as *const () as usize), (PHONE_APP_DOT, point as *const () as usize),
        (MAP_SPRITE_ADD, map_figure as *const () as usize), (MAP_SPRITE_SWAP, map_swap as *const () as usize), (MAP_STYLE_ADD, map_style as *const () as usize), (TEXT_KEY, text_key as *const () as usize),
        (PHONE_CONTACT_ADD, contact_add as *const () as usize), (PHONE_CONTACT_REMOVE, contact_remove as *const () as usize), (MISSION_FLAG_GET, mission_flag as *const () as usize),
        (TEXTURE_SET_REQUEST, picture_ask as *const () as usize), (TEXTURE_SET_RELEASE, picture_free as *const () as usize),
    ] {
        t.f[i] = f;
    }
    true
}
fn memory(pos: u64, to: &mut [u8]) -> bool {
    if !on_game_thread() {
        wait_apart();
        return APART.lock().unwrap().as_ref().is_some_and(|m| find(m, pos, to));
    }
    let game = j(GAME.get() as *mut c_void);
    game.heavy_calls.push((game.frame, 0));
    MEMORY.with_borrow(|m| find(m, pos, to))
}
fn pad() -> Option<PadState> {
    let plugged = |buttons| PadState { buttons, stick: [0; 2], real: true };
    if !on_game_thread() {
        wait_apart();
        return PAD_APART.load(SeqCst).then(|| plugged(0));
    }
    let answer = BUTTONS.get().map(plugged);
    if answer.is_none() {
        let game = j(GAME.get() as *mut c_void);
        game.no_pad.push(game.frame);
    }
    answer
}

/// The table of VISE up to what puts a function of the mod in front of one of the game.
#[repr(C)]
struct WholeHost {
    known: Host,
    more: [usize; 18],
    hook: extern "C" fn(*mut c_void, *const HookOrder, *mut Handle) -> i32,
}

/// The game and the mod together, with what a player would do.
struct Session {
    game: Box<Game>,
    m: Mod,
    _h: Box<WholeHost>,
    /// Frames in a row with a phone press locked and the app closed, and with a target of the mod without the app.
    stuck: usize,
}

const ENTER: u8 = 0x0D;
const BACK: u8 = 0x08;
const BOTTOM: u8 = 0x28;
const TOP: u8 = 0x26;
const TAB: u8 = 0x45;
const LEFT: u8 = 0x25;
const RIGHT: u8 = 0x27;
const EXTRA: u8 = 0x46;
const STREET: V3 = [0.0, 0.0, 30.0];
const GARAGE: V3 = [-6628.0, 3660.0, 5.0];
/// The number of the first person of the game; vehicles come after 2 000 000.
const PEOPLE: u64 = 1_000_000;

impl Session {
    fn new() -> Self {
        Self::with_table(std::mem::size_of::<Host>())
    }
    /// `size` is how much of the table of VISE there is.
    fn with_table(size: usize) -> Self {
        let mut game = Box::new(Game {
            frame: 0, player: None, heading: 0.4, interior: 0, minutes: 600, objects: vec![], incoming: vec![], next: 100, erased_count: vec![], lacks: vec![], people: vec![], sites: vec![], vehicles: vec![], doors: vec![], stopped_by: None, lines: [0; 2], camera: None, no_body: false, in_hand_now: 0, numbers: 0, held_by: None, prompt_down: false, holds: None, silent_rings: false, character: JASON, shocks: vec![], stunned_until: 0, births: vec![], birth_lag: 15, birth_side: 0x02B8_FA80,
            refuse_people: false, vehicles_made: 0, models: HashMap::new(), around: vec![], player_health: 200, player_car: None, aimed: None, player_shoots: false,
            aims: false, faced: None, faced_by: FACED, options: vec![], drops_options: false, no_way: false, car_turn: 0.0, leaning: vec![], clothes: vec![], outfits_made: 0,
            player_guns: vec![], no_room_for_guns: false, damage: [0; 2], no_floor: false, mute: vec![], asked_floor: 0, gives_up: false, solids: vec![], gates: false, walls: vec![], faces: vec![], boxes: vec![], home: None, belongings: vec![], lamps: BTreeMap::new(), sets: BTreeMap::new(), rules: vec![], gaze: None, tilt: 0.3, gazes: vec![], emptied: vec![], look: false, mission: false, objectives: vec![], subtitles: vec![],
            roads: vec![], long_gestures: false, no_pad: vec![], no_group: false, no_leader: false, off_the_map: vec![], no_colors: false, refused: 0, group_reach: 20.0, wanted: false, called_off: 0, group_walks: true, sat: 0, destination: None, takes_destination: [true; 2],
            pictures: HashMap::new(), other_pictures: 0, drawn: vec![], drawn_before: vec![],
            contacts: HashMap::new(), no_contacts: false, messages: vec![], answers: vec![], chosen: None, rings: vec![],
            wallet: 200_000, bank: 0, debits: vec![], no_buckme: false, bills: vec![], refuse_bill: false, refuse_objects: false, lag: 7, dots: vec![], icons: vec![], on_map: [0; 3], map_refuses: 0, images: HashMap::new(), contents: HashMap::new(),
            worst_loose: 0, saves: HashMap::new(), failed_name: "", generation: 1, present: 0, phone: false, launched: false, app: 0,
            highlight: APP, known: APP, selectable: true, lost: false, says_late: false, known_before: APP, pages: 1, page: 0, known_at: 0, phone_asked: 0, fills: 0, others_opened: 0, off: vec![], arrows: [false; 4],
            point: false, about: 0, locks: HashMap::new(), events: vec![], log_text: vec![], disabled: 0, errors: vec![],
            alone: vec![], heard: [false; 3], crouching: false, crouches: 0,
            manner: Style { no_object: false, model: PHONE_MODEL, lowers: 1, lock_leaks: false, lookup: 0, other_thing: false, arrives: 0, screen: MOD_SCREEN, arrows_leak: false, families: 7 },
            opened_since: None, hidden_until: 0, heavy_calls: vec![], sluggish: None,
            rooms: vec![(555, 0x6F88_FAD2_9161_0126, GARAGE, 11.0)],
            hand: None, order: 0, draws: vec![], draws_before: vec![], target: 0, panel: None, in_panel: vec![], placed: 0, deliveries: 0,
            worst_deliveries: 0, all_deliveries: 0, other_images: 0, back_on_pad: 0, taps: vec![], in_front: true,
            texts: [(SHOWER, "Shower".to_string())].into(), overridden: HashMap::new(), hidden: HashSet::new(), explored: HashSet::new(), official: BTreeMap::new(), moved: HashMap::new(), swaps: HashMap::new(), hooks: HashMap::new(), held_back: HashMap::new(), leaving: false, back_key: BACK,
            before: [false; 2], back_at: vec![], open_at: vec![],
        });
        GAME.set(&mut *game);
        KEYS.with_borrow_mut(|t| *t = [false; 256]);
        BUTTONS.set(None);
        GAME_PAD.set(0);
        MEMORY.with_borrow_mut(|m| m.clear());
        let known = Host {
            size: size as u32, largest: 1, smallest: 10, ctx: &mut *game as *mut Game as *mut c_void,
            log, register_tick: reg, unregister_tick: without, query_capability: cap, register_ui: 0, unregister_ui: 0, invoke_native: native,
        };
        let h = Box::new(WholeHost { known, more: [0; 18], hook });
        let outside = Outside {
            key: |t| KEYS.with_borrow(|k| k[t as usize]),
            pad,
            letter: |t, shift, _| {
                // Like the Brazilian keyboard: the tilde and the acute accent wait for the vowel.
                let c = match t {
                    0x30..=0x39 | 0x41..=0x5A => t as char,
                    0xBA => 'Ç',
                    0xDE => return Some((if shift { '^' } else { '~' }, true)),
                    0xDB => return Some((if shift { '`' } else { '´' }, true)),
                    0xBD => '-',
                    _ => return None,
                };
                Some((if shift { c } else { c.to_lowercase().next().unwrap() }, false))
            },
            in_front: || j(GAME.get() as *mut c_void).in_front,
            ui_table,
            memory,
            tap: |t, down| {
                KEYS.with_borrow_mut(|k| k[t as usize] = down);
                j(GAME.get() as *mut c_void).taps.push((t, down));
            },
        };
        let m = Mod::new(unsafe { Bridge::new(&*h as *const WholeHost as *const Host, outside) });
        Session { game, m, _h: h, stuck: 0 }
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.game.next_frame();
            self.m.update(1.0 / 30.0);
            // The same frame again, as VISE does with several scripts: it must not count twice.
            self.m.update(0.0);
            // With the home screen lost by VISE the mod follows the highlight by the arrows, and in the mess it can end up on
            // the icon next to it: then Accept opens the mod there, until the phone is put away.
            let guesses = self.game.phone && self.game.lost && self.game.held() == [1, 0, 0];
            let is_free = guesses || self.game.held() == [0; 3] || self.game.waits_on_icon() || self.m.screen().is_some_and(Screen::on_phone);
            self.stuck = if is_free { 0 } else { self.stuck + 1 };
            let close_up = matches!(self.m.screen(), Some(Screen::Keypad(_)));
            if !close_up && self.game.player.is_some() && (self.game.camera.is_some() || self.game.no_body) {
                self.game.errors.push("the camera of the keypad stayed after it".into());
            }
        }
    }
    fn seconds(&mut self, s: f32) {
        self.frames((s * 30.0) as usize);
    }
    /// Waits for the painting, which runs on another thread.
    fn paint(&mut self) {
        for q in 0..400 {
            self.frames(1);
            if !self.m.is_painting() {
                return self.frames(2);
            }
            // On a busy PC the painting takes long on the clock: the wait grows, the frames do not.
            std::thread::sleep(std::time::Duration::from_millis(if q < 100 { 1 } else { 20 }));
        }
        self.frames(2);
    }
    fn key(&mut self, t: u8) {
        KEYS.with_borrow_mut(|k| k[t as usize] = true);
        self.frames(2);
        KEYS.with_borrow_mut(|k| k[t as usize] = false);
        self.frames(2);
    }
    /// A button of a pad that XInput does not know.
    fn button(&mut self, b: u16) {
        GAME_PAD.set(b);
        self.frames(3);
        GAME_PAD.set(0);
        self.frames(3);
    }
    fn go(&mut self, pos: V3, interior: i32) {
        self.game.player = Some(pos);
        self.game.interior = interior;
        self.seconds(1.0);
    }
    fn press_prompt(&mut self, text: &str) {
        let player = self.game.player.unwrap();
        let b = self.game.dots.iter_mut().filter(|b| b.text.contains(text)).min_by(|a, b| distance(a.pos, player).total_cmp(&distance(b.pos, player)));
        let b = b.unwrap_or_else(|| panic!("there is no prompt {text}"));
        b.complete = true;
        let id = b.id;
        // The game key that pressed the prompt is the same as accept: it must not choose anything on the screen that
        // opens.
        KEYS.with_borrow_mut(|k| k[ENTER as usize] = true);
        self.frames(3);
        KEYS.with_borrow_mut(|k| k[ENTER as usize] = false);
        self.frames(2);
        self.game.dots.iter_mut().filter(|b| b.id == id).for_each(|b| b.complete = false);
    }
    /// Goes next to someone, faces them and holds the button to aim.
    fn face(&mut self, id: u64) {
        let to = self.game.people.iter().find(|x| x.id == id).expect("nobody to face").pos;
        self.go([to[0] + 1.5, to[1], to[2]], 0);
        self.look_at(id);
    }
    fn look_at(&mut self, id: u64) {
        let to = self.game.people.iter().find(|x| x.id == id).expect("nobody to face").pos;
        let me = self.game.player.unwrap();
        self.game.heading = (-(to[0] - me[0])).atan2(to[1] - me[1]);
        (self.game.aims, self.game.faced) = (true, Some(id));
        self.seconds(0.5);
    }
    fn stop_facing(&mut self) {
        (self.game.aims, self.game.faced) = (false, None);
        self.frames(4);
    }
    /// What can be done with who is faced, from the top.
    fn options(&self) -> Vec<String> {
        self.game.options.iter().filter(|o| o.shows).map(|o| self.game.texts[&o.text].clone()).collect()
    }
    fn press_option(&mut self, text: &str) {
        let here = self.options();
        let i = here.iter().position(|t| t.contains(text)).unwrap_or_else(|| panic!("there is no option {text} in {here:?}: {:#?}", self.game.log_text));
        // The press lasts one frame, the one the mod is about to see.
        let id = self.game.options.iter().filter(|o| o.shows).nth(i).unwrap().id;
        self.game.next_frame();
        self.game.options.iter_mut().filter(|o| o.id == id).for_each(|o| o.pressed = true);
        self.m.update(1.0 / 30.0);
        self.m.update(0.0);
        self.frames(2);
    }
    /// What shows with the pointer over an icon.
    fn words(&self, i: &Icon) -> &str {
        self.game.overridden.get(&i.name).or(self.game.texts.get(&i.name)).map_or("", String::as_str)
    }
    /// The icon with exactly these words, and where it is.
    fn icon_of(&self, words: &str) -> Option<(i32, V3)> {
        self.game.icons.iter().find(|i| self.words(i) == words).map(|i| (i.id, i.pos))
    }
    /// The places whose own icon is not on the map.
    fn without_icon(&self) -> Vec<usize> {
        (0..PLACES.len()).filter(|i| self.game.hidden.contains(&PLACES[*i].id)).collect()
    }
    /// Holds the key of a line for this long.
    fn hold_line(&mut self, text: &str, seconds: f32) {
        let here = self.options();
        let i = here.iter().position(|t| t.contains(text)).unwrap_or_else(|| panic!("there is no line {text} in {here:?}: {:#?}", self.game.log_text));
        self.game.holds = self.game.options.iter().filter(|o| o.shows).nth(i).map(|o| o.action);
        self.seconds(seconds);
        self.game.holds = None;
        self.frames(3);
    }
    /// The dots of the ones at work: which job, and where.
    fn workers(&self) -> Vec<(u32, V3)> {
        self.game.icons.iter().filter(|i| is_job(i.style)).map(|i| (i.style, i.pos)).collect()
    }
    /// Icons of the map that are not the dots of who works.
    fn icons(&self) -> usize {
        self.game.icons.iter().filter(|i| !is_job(i.style)).count()
    }
    /// The places whose icon, the one of the game, has the crown and the color of the gang.
    fn dressed(&self) -> Vec<usize> {
        let (r, g, b) = self.g().rgb();
        let style = TURF_STYLE + u32::from_be_bytes([0, r, g, b]);
        let is_whole = |o: &Official| o.number.is_some() && o.figure == GANG_FIGURE && o.wears == [OF_THE_STORY, style];
        let mut v: Vec<usize> = self.game.official.iter().filter(|(_, o)| is_whole(o)).map(|(i, _)| *i).collect();
        v.sort();
        v
    }
    /// The ones that are as in the story.
    fn of_the_story(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.game.official.iter().filter(|(_, o)| o.number.is_some() && o.figure != GANG_FIGURE && o.wears == [OF_THE_STORY]).map(|(i, _)| *i).collect();
        v.sort();
        v
    }
    fn open_on_phone(&mut self) {
        self.tap_app();
        self.wait_for_symbol();
    }
    fn wait_for_symbol(&mut self) {
        // The phone has 1.5 s to reach the hand, and the symbol stays about 0.6 s more.
        for _ in 0..100 {
            if !self.m.is_opening() {
                return self.frames(2);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
            self.frames(1);
        }
        panic!("the symbol does not leave the glass");
    }
    fn tap_app(&mut self) {
        self.game.open_phone(APP);
        self.frames(5);
        self.game.launched = true;
        self.frames(3);
        assert!(matches!(self.m.screen(), Some(Screen::Home | Screen::Start)), "{:?}", self.m.screen());
        self.frames(2);
    }
    /// Goes to the row that does this and presses it.
    fn choose(&mut self, what: impl Fn(&Act) -> bool) {
        let rows = self.m.menu().rows(self.g());
        let to = rows.iter().position(|r| what(&r.act)).unwrap_or_else(|| panic!("no such row at {:?}: {rows:#?}", self.m.screen()));
        for _ in 0..rows.len() {
            if self.m.menu().cursor() == to {
                break;
            }
            self.key(BOTTOM);
        }
        assert_eq!(self.m.menu().cursor(), to);
        self.key(ENTER);
    }
    fn page(&mut self, wanted: Screen) {
        self.choose(|a| *a == Act::Go(wanted));
        assert_eq!(self.m.screen(), Some(wanted));
    }
    /// How many times a sentence shows up in the log.
    fn log_text(&self, sentence: &str) -> usize {
        self.game.log_text.iter().filter(|r| r.contains(sentence)).count()
    }
    fn put_phone_away(&mut self) {
        self.game.phone = false;
        self.frames(3);
        assert_eq!(self.m.screen(), None);
    }
    fn pass_hours(&mut self, h: i64) {
        for _ in 0..h * 4 {
            self.game.minutes += 15;
            self.seconds(0.6);
        }
    }
    fn g(&self) -> &Gang {
        self.m.gang().expect("no gang")
    }
    fn g_mut(&mut self) -> &mut Gang {
        self.m.gang_mut().expect("no gang")
    }
    fn correct(&mut self) {
        assert!(self.game.errors.is_empty(), "{:#?}", self.game.errors);
        assert!(self.game.worst_loose <= 40, "{} images in one frame", self.game.worst_loose);
        assert!(self.game.worst_deliveries <= 1, "{} images delivered in one frame", self.game.worst_deliveries);
        assert!(!self.game.log_text.iter().any(|r| r.contains("IT IS NOT") || r.starts_with("vicecrew: function") || r.contains("answered") && !r.ends_with("true")), "{:#?}", self.game.log_text);
    }
    /// A gang that already exists, at one of the places of the map, with the player in it.
    fn at(place: usize) -> Self {
        let mut p = Session::new();
        p.settle_at(place);
        p
    }
    fn settle_at(&mut self, place: usize) {
        let p = self;
        p.seconds(1.0);
        p.go(PLACES[place].pos, 0);
        let g = p.g_mut();
        (g.founded, g.name, g.cash) = (true, "Os Caras".into(), 100_000);
        g.relations = [0; 8];
        g.settle(Hq { place: place as u8, pos: PLACES[place].pos });
        p.seconds(0.5);
    }
    /// The same, with everything of the headquarters around the player.
    fn working(place: usize) -> Self {
        let mut p = Session::at(place);
        let [x, y, z] = PLACES[place].pos;
        let spot = |dx: f32, dy: f32| Some(Spot { x: x + dx, y: y + dy, z: z - 1.0, heading: 0.0 });
        let g = p.g_mut();
        for (thing, at) in [(Thing::Shelf(0), spot(3.0, 4.0)), (Thing::Drums, spot(0.5, 4.0)), (Thing::Bench(0), spot(-6.0, 4.0))] {
            g.put(thing, at);
        }
        g.gate = Some(Spot { x: x + 8.0, y: y - 8.0, z, heading: 2.0 });
        p.seconds(1.0);
        p
    }
    /// All the furniture there can be, in a row.
    fn furnish(&mut self, place: usize) {
        let [x, y, z] = PLACES[place].pos;
        let g = self.g_mut();
        (g.shelves, g.benches) = (4, 2);
        let mut last = (Thing::Keys, Spot { x: x - 7.0, y: y + 4.0, z: z - 1.0, heading: 0.0 });
        for thing in Thing::ALL {
            last = (thing, if thing == last.0 { last.1 } else { last.0.beside(last.1, thing) });
            g.put(thing, Some(last.1));
        }
    }
    /// From the phone to a piece of furniture in the hand of the player.
    fn pick_up(&mut self, act: Act) {
        self.open_on_phone();
        self.page(Screen::Base);
        self.page(Screen::Furniture);
        self.choose(|a| *a == act);
    }
    /// Puts someone in the gang without going through the street.
    fn member(&mut self, job: Job, weapon: Option<u8>) -> u16 {
        let g = self.g_mut();
        let mut c = g.candidate(&[]);
        (c.member.job, c.member.weapon, c.member.xp) = (job, weapon, 0);
        let key = key_of(&c.member);
        g.crew.push(c.member);
        key
    }
    /// The person of the gang in the world.
    fn body(&self, key: u16) -> Option<&Person> {
        let a = self.m.cast().get(Who::Member(key))?;
        self.game.people.iter().find(|x| x.id == a.h[0])
    }
    /// Waits for the ones who go with the player to be next to them.
    fn gather(&mut self) {
        for _ in 0..120 {
            let keys: Vec<u16> = self.g().crew.iter().filter(|m| m.follows).map(key_of).collect();
            let me = self.game.player.unwrap();
            if keys.iter().all(|k| self.body(*k).is_some_and(|x| x.grouped && distance(x.pos, me) < 12.0)) {
                return;
            }
            self.seconds(0.5);
        }
        panic!("someone did not come: {:#?} {:#?}", self.game.people, self.game.log_text);
    }
    /// The player goes to a place at this speed, in meters per second.
    fn walk(&mut self, to: V3, speed: f32) {
        for _ in 0..10_000 {
            let at = self.game.player.unwrap();
            let d = distance(at, to);
            if d < 0.1 {
                return;
            }
            let k = (speed / 30.0 / d).min(1.0);
            self.game.player = Some([0, 1, 2].map(|i| at[i] + (to[i] - at[i]) * k));
            self.frames(1);
        }
    }
    /// A vehicle with the player at the wheel.
    fn drive(&mut self) -> u64 {
        let id = 2 * PEOPLE + 900_000;
        self.game.vehicles.push(Vehicle { id, model: 5, pos: self.game.player.unwrap(), health: 1000, driver: Some(PLAYER), drives: false, after: None, class: 1, lock: 1, lights: false, stolen: true, owned: false, awake: true });
        self.game.player_car = Some(id);
        id
    }
    fn get_out(&mut self) {
        let id = self.game.player_car.take();
        self.game.vehicles.iter_mut().filter(|v| Some(v.id) == id).for_each(|v| v.driver = None);
    }
    /// Everything the mod has in the world, to compare with what it should have.
    fn standing(&self) -> usize {
        self.game.of_mod().len()
    }
    fn count(&self, model: &str) -> usize {
        self.game.objects.iter().filter(|o| o.model == mm3_64(model) && o.vanishes_at == i32::MAX).count()
    }
    fn type_name(&mut self, keys: &[u8]) {
        keys.iter().for_each(|k| self.key(*k));
        // An arrow leaves the typing and, from the first line, goes to Save.
        self.key(TOP);
        self.key(ENTER);
    }
    /// Loads what was saved last, as the game does after dying or from the menu.
    fn load(&mut self) {
        let at = self.game.player;
        self.game.new_world();
        self.game.phone = false;
        self.game.player = None;
        self.seconds(1.0);
        self.game.player = at;
        self.seconds(0.5);
    }
    /// Turns the mod off and on again in the same game, as when the plugin is loaded again.
    fn reload(self, clean: bool) -> Self {
        let Session { mut game, mut m, .. } = self;
        m.shut_down(clean);
        drop(m);
        let mut p = Session::new();
        std::mem::swap(&mut *p.game, &mut *game);
        p
    }
    /// Someone of theirs dies.
    fn kill_one(&mut self) -> bool {
        let of_war: Vec<u64> = self.game.people.iter().filter(|x| x.of_mod && x.health > 0 && x.task == Task::Fight(PLAYER)).map(|x| x.id).collect();
        let Some(id) = of_war.first() else { return false };
        self.game.people.iter_mut().filter(|x| x.id == *id).for_each(|x| x.health = 0);
        true
    }
    /// Kills one by one until the fight is over.
    fn win(&mut self) -> usize {
        let mut n = 0;
        for _ in 0..600 {
            if self.m.war().is_none() {
                return n;
            }
            n += self.kill_one() as usize;
            self.seconds(0.5);
        }
        panic!("the fight does not end: {:#?}", self.game.log_text);
    }
}

/// One of the places for sale, with guards of the game around it, and one of a gang.
fn for_sale() -> usize {
    (0..PLACES.len()).filter(|i| PLACES[*i].owner == LOCALS).min_by_key(|i| PLACES[*i].price).unwrap()
}
fn of_a_gang() -> usize {
    (0..PLACES.len()).find(|i| PLACES[*i].owner == 0).unwrap()
}
fn near(place: usize, dx: f32, dy: f32) -> V3 {
    let [x, y, z] = PLACES[place].pos;
    [x + dx, y + dy, z]
}

#[test]
fn enter_after_typing_saves_the_name() {
    let mut p = Session::new();
    p.seconds(1.0);
    p.go(near(for_sale(), 10.0, 0.0), 0);
    p.open_on_phone();
    // On the other pages of the phone, its own key puts it away and Esc pauses the game.
    const PAUSE_MAP_PHONE: [u32; 3] = [0xD82E_0BD2, 0xE31C_6A41, 0x4CF8_71D0];
    p.seconds(0.1);
    assert!(!PAUSE_MAP_PHONE.iter().any(|a| p.game.off.contains(a)));
    p.page(Screen::Name);
    // Many players have the pause on P, the map on M and the phone on N: here they are only letters.
    p.seconds(0.1);
    assert!(PAUSE_MAP_PHONE.iter().all(|a| p.game.off.contains(a)));
    // The highlight stays on the first key of the screen's keyboard, and Enter is not for it.
    b"OS\x20CARAS".iter().for_each(|k| p.key(*k));
    p.key(ENTER);
    assert_eq!((p.m.screen(), p.g().name.as_str()), (Some(Screen::Start), "Os Caras"));
    // With the arrows it is the other way around: Enter presses the highlighted key.
    p.page(Screen::Name);
    p.key(ENTER);
    assert_eq!((p.m.screen(), p.g().name.as_str()), (Some(Screen::Name), "Os Caras"));
}

#[test]
fn the_route_is_the_players_own_destination() {
    // By the icon of the place; if the game does not take that, by the point.
    for takes in [[true, true], [false, true]] {
        let (mut p, place) = (Session::at(for_sale()), of_a_gang());
        p.game.takes_destination = takes;
        p.go(near(place, 400.0, 0.0), 0);
        let to = door(place as u8);
        p.m.show_the_way(PLACES[place].pos);
        p.seconds(4.0);
        assert_eq!(p.game.destination, Some((to, true)), "{:#?}", p.game.log_text);
        assert_eq!(p.log_text("route on the map by"), 1);
        let icons = p.game.icons.len();
        // Asking for another one takes the place of the first.
        let other = (0..PLACES.len()).filter(|i| PLACES[*i].owner == LOCALS).max_by_key(|i| PLACES[*i].price).unwrap();
        p.m.show_the_way(PLACES[other].pos);
        p.seconds(4.0);
        assert_eq!((p.game.destination, p.game.icons.len()), (Some((door(other as u8), true)), icons));
        // Getting there ends it.
        p.m.show_the_way(PLACES[place].pos);
        p.seconds(4.0);
        p.go(near(place, 10.0, 0.0), 0);
        p.seconds(2.0);
        assert!(p.game.destination.is_none() && p.game.icons.iter().all(|i| i.pos != to), "{:?}", p.game.destination);
        // The one the player sets by hand is theirs: the mod lets go of its own, and does not take that one away.
        p.go(near(place, 400.0, 0.0), 0);
        p.m.show_the_way(PLACES[place].pos);
        p.seconds(4.0);
        p.game.destination = Some((STREET, false));
        p.seconds(3.0);
        assert!(p.game.icons.iter().all(|i| i.pos != to));
        assert_eq!(p.game.destination, Some((STREET, false)));
        p.correct();
    }
    let (mut p, place) = (Session::at(for_sale()), of_a_gang());
    p.game.takes_destination = [false; 2];
    p.go(near(place, 400.0, 0.0), 0);
    p.m.show_the_way(PLACES[place].pos);
    p.seconds(20.0);
    assert_eq!(p.log_text("did not take the destination"), 1, "{:#?}", p.game.log_text);
    assert!(p.game.icons.iter().any(|i| i.pos == door(place as u8)), "the mark at least");
    p.correct();
}

#[test]
fn from_a_name_to_a_gang_that_works() {
    let mut p = Session::new();
    p.seconds(1.0);
    p.go(near(for_sale(), 10.0, 0.0), 0);
    assert!(!p.g().founded && p.game.icons.is_empty() && p.standing() == 0);
    // The name, on the real keyboard, and the color.
    p.open_on_phone();
    assert_eq!(p.m.screen(), Some(Screen::Start));
    p.choose(|a| *a == Act::Found);
    assert_eq!((p.m.screen(), p.m.message()), (Some(Screen::Start), Some("Choose a name first")));
    p.page(Screen::Name);
    p.type_name(b"OS\x20CARAS");
    assert_eq!((p.m.screen(), p.g().name.as_str()), (Some(Screen::Start), "Os Caras"));
    p.choose(|a| *a == Act::Found);
    assert!(p.g().founded);
    assert_eq!(p.m.screen(), Some(Screen::Home));
    // The place: out of the phone, on the whole screen, with the photos.
    p.page(Screen::Base);
    p.choose(|a| *a == Act::Full(Screen::Places));
    p.seconds(1.5);
    p.paint();
    assert_eq!((p.m.screen(), p.game.phone), (Some(Screen::Places), false));
    let place = for_sale() as u8;
    p.choose(|a| *a == Act::Go(Screen::Place(place)));
    p.game.wallet = PLACES[place as usize].price + 50_000;
    p.seconds(1.5);
    p.choose(|a| *a == Act::BuyPlace(place));
    p.seconds(1.0);
    assert_eq!((p.game.wallet, p.g().hq.map(|h| h.place), p.g().turf()), (50_000, Some(place), 1));
    p.key(BACK);
    p.key(BACK);
    assert_eq!(p.m.screen(), None);
    // The crown is on the map.
    p.seconds(1.0);
    let crown = p.game.icons.iter().find(|i| !is_job(i.style)).cloned().unwrap();
    assert!(is_crown(crown.style) && p.icons() == 1);
    // Alone there, with what the game's own said.
    assert_eq!(p.without_icon(), [place as usize]);
    let name = PLACES[place as usize].name;
    assert!(p.words(&crown).starts_with(&format!("OS CARAS~n~{name} is the headquarters of Os Caras.")), "{}", p.words(&crown));
    // On the ground floor.
    assert!(p.game.icons.iter().any(|i| i.pos == door(place)), "{:?}", p.game.icons);
    // The furniture, in the player's hand.
    for (thing, model) in [(Thing::Shelf(0), SHELF), (Thing::Drums, DRUM), (Thing::Bench(0), TABLE)] {
        p.go(near(place as usize, if thing == Thing::Bench(0) { -4.0 } else { 3.0 * thing.number() as f32 - 12.0 }, 0.0), 0);
        p.pick_up(Act::Put(thing));
        p.seconds(3.0);
        assert!(p.m.is_placing() && !p.game.phone, "{:#?}", p.game.log_text);
        assert_eq!(p.count(model), 1);
        p.key(TOP);
        p.key(TAB);
        p.key(EXTRA);
        p.seconds(1.0);
        p.key(ENTER);
        assert!(!p.m.is_placing());
        p.seconds(3.0);
    }
    assert_eq!(p.g().placed().count(), 3);
    assert_eq!(p.count(DRUM), 1, "the 20 of material it starts with");
    // People, on the street.
    p.game.wallet = 50_000;
    p.open_on_phone();
    p.page(Screen::Crew);
    p.choose(|a| *a == Act::Scout);
    p.put_phone_away();
    p.seconds(12.0);
    assert_eq!((p.standing(), p.icons()), (3, 4), "{:#?}", p.game.log_text);
    for n in 1..=3 {
        let id = p.game.people.iter().filter(|x| x.of_mod && !x.grouped).map(|x| x.id).next().unwrap();
        p.face(id);
        p.press_option("Recruit");
        p.stop_facing();
        p.seconds(1.0);
        assert_eq!((p.g().crew.len(), p.g().followers()), (n, n));
    }
    p.gather();
    assert!(p.game.of_mod().iter().all(|x| x.side == PLAYER_SIDE && x.grouped), "{:#?}", p.game.people);
    assert!(p.game.wallet < 50_000);
    // The work: orders in the group, and the hours go by.
    p.go(PLACES[place as usize].pos, 0);
    p.open_on_phone();
    p.page(Screen::Group);
    p.choose(|a| *a == Act::Order(Order::All(Job::Gather)));
    p.put_phone_away();
    p.g_mut().stock.material = 30;
    p.pass_hours(3);
    assert!(p.g().stock.material > 30 && p.g().cash > 0);
    assert!(p.count(DRUM) > 1, "more material, more drums");
    p.correct();
}

#[test]
fn loading_a_save_brings_everything_back_together() {
    let place = for_sale();
    let mut p = Session::working(place);
    let keys = [p.member(Job::Guard, Some(3)), p.member(Job::Make, None), p.member(Job::Idle, None)];
    p.g_mut().stock.goods = [15, 0, 0];
    p.seconds(15.0);
    assert_eq!(p.standing(), 3, "{:#?}", p.game.log_text);
    let objects = p.game.objects.len();
    assert!(objects >= 5);
    for _ in 0..3 {
        p.load();
        p.seconds(20.0);
        assert_eq!((p.g().crew.len(), p.standing()), (3, 3));
        assert!(keys.iter().all(|k| p.body(*k).is_some()));
        assert_eq!((p.game.objects.len(), p.m.props_ready(), p.icons()), (objects, objects, 1));
        assert_eq!(p.game.dots.iter().filter(|b| b.text == "PRODUCT SHELF").count(), 1, "{:?}", p.game.dots);
    }
    // A save without a gang: nothing of it stays.
    p.game.saves.clear();
    p.load();
    p.seconds(5.0);
    assert!(!p.g().founded);
    assert_eq!((p.standing(), p.game.objects.len(), p.game.icons.len()), (0, 0, 0));
    p.correct();
}

#[test]
fn turning_the_mod_off_and_on_does_not_double_anything() {
    let place = for_sale();
    let mut p = Session::working(place);
    let keys = [p.member(Job::Guard, Some(3)), p.member(Job::Gather, None), p.member(Job::Sell, None)];
    let g = p.g_mut();
    g.stock.goods = [40, 0, 0];
    g.rides.push(Owned { ride: 0, spot: Some(Spot { x: PLACES[place].pos[0] + 15.0, y: PLACES[place].pos[1], z: PLACES[place].pos[2], heading: 1.0 }) });
    p.seconds(40.0);
    let still = |p: &Session| p.game.objects.iter().filter(|o| ![mm3_64("prop_am_toolbox_01a"), mm3_64("prop_am_jerrycan_01a")].contains(&o.model)).count();
    let vehicles = p.game.vehicles.len();
    assert_eq!((p.standing(), vehicles), (3, 1), "{:#?}", p.game.log_text);
    for clean in [true, true, false, true] {
        p = p.reload(clean);
        if clean {
            assert_eq!(p.standing(), 0, "nobody stays behind");
            assert_eq!(p.game.objects.iter().filter(|o| o.vanishes_at == i32::MAX).map(|o| (o.model, o.pos, o.held_by)).collect::<Vec<_>>(), vec![], "nor what they carried, nor the furniture");
        }
        p.seconds(40.0);
        // The work goes on in the meantime: what is in the world is what the mod knows of, and nothing else.
        assert_eq!((p.standing(), still(&p), p.game.vehicles.len(), p.game.vehicles_made), (3, p.m.props_ready(), vehicles, 1), "{:#?} {:#?}", p.game.log_text, p.game.objects);
        assert!(keys.iter().all(|k| p.body(*k).is_some()));
    }
    // And when it leaves without a chance to clean up, the next one does it.
    let left_over = p.game.add_person(mm3_64(LOOKS[0].model), PLACES[place].pos, 0.0, true);
    p.game.people.iter_mut().filter(|x| x.id == left_over).for_each(|x| x.side = PLAYER_SIDE);
    p = p.reload(true);
    p.seconds(1.0);
    assert!(p.game.people.iter().all(|x| x.id != left_over));
    p.correct();
}

#[test]
fn a_save_that_was_not_read_is_never_overwritten() {
    let mut p = Session::new();
    p.game.saves.insert("vicecrew".into(), b"0102".to_vec());
    p.game.present = -1;
    p.go(STREET, 0);
    p.seconds(8.0);
    assert!(p.m.gang().is_none());
    assert_eq!((p.game.saves["vicecrew"].as_slice(), p.game.events.len()), (&b"0102"[..], 1));
    // Read, but damaged: it does not touch it either.
    p.game.present = 0;
    p.game.generation = 2;
    p.seconds(8.0);
    assert!(p.m.gang().is_none());
    assert_eq!(p.game.saves["vicecrew"], b"0102");
    p.correct();
}

#[test]
fn money_the_game_does_not_take_undoes_the_purchase() {
    let mut p = Session::at(for_sale());
    p.g_mut().cash = 0;
    p.open_on_phone();
    p.page(Screen::Shop);
    p.page(Screen::ShopGuns);
    p.game.refuse_bill = true;
    p.choose(|a| *a == Act::BuyVest);
    assert_eq!(p.g().stock.vests, 1);
    p.seconds(3.0);
    assert_eq!((p.g().stock.vests, p.m.message()), (0, Some("The payment did not go through. Nothing changed")));
    p.game.refuse_bill = false;
    let before = p.game.wallet;
    p.choose(|a| *a == Act::BuyVest);
    p.seconds(3.0);
    assert_eq!((p.g().stock.vests, p.game.wallet), (1, before - VEST_PRICE));
    // Nothing in the wallet: BuckMe pays.
    (p.game.wallet, p.game.bank) = (0, 10_000);
    p.seconds(1.5);
    p.choose(|a| *a == Act::BuyMedkit);
    p.seconds(3.0);
    assert_eq!((p.g().stock.medkits, p.game.bank), (1, 10_000 - MEDKIT_PRICE));
    p.correct();
}

#[test]
fn a_thing_asked_for_right_before_a_save_loads_does_not_stay() {
    let mut p = Session::working(for_sale());
    p.g_mut().stock.material = 30;
    p.seconds(12.0);
    assert_eq!(p.count(DRUM), 1);
    let saved = p.game.saves.clone();
    // The save loads and, before the mod notices, one more drum is on its way.
    p.game.lag = 40;
    p.g_mut().stock.material = 60;
    p.m.props_soon();
    for _ in 0..60 {
        p.frames(1);
        if !p.game.incoming.is_empty() {
            break;
        }
    }
    let coming = std::mem::take(&mut p.game.incoming);
    assert!(!coming.is_empty());
    p.game.new_world();
    (p.game.incoming, p.game.saves) = (coming, saved);
    p.game.lag = 7;
    p.seconds(80.0);
    assert_eq!(p.m.props_ready(), p.game.objects.len(), "{:?}", p.game.objects.iter().map(|o| (o.id, o.model, o.pos, o.frozen)).collect::<Vec<_>>());
    p.correct();
}

#[test]
fn a_disbanded_gang_leaves_nothing_and_another_can_begin() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.member(Job::Guard, Some(3));
    p.member(Job::Gather, None);
    p.seconds(20.0);
    assert!(p.standing() == 2 && !p.game.objects.is_empty());
    p.open_on_phone();
    p.page(Screen::Base);
    p.choose(|a| *a == Act::Disband);
    assert!(p.g().founded, "asks first");
    p.choose(|a| *a == Act::Disband);
    assert!(!p.g().founded && p.g().crew.is_empty() && p.g().hq.is_none());
    assert_eq!(p.m.screen(), None);
    p.game.phone = false;
    p.seconds(12.0);
    assert_eq!((p.standing(), p.game.objects.len(), p.game.icons.len()), (0, 0, 0), "{:#?}", p.game.objects);
    // The save has it, and it stays that way after loading.
    p.load();
    p.seconds(2.0);
    assert!(!p.g().founded);
    p.open_on_phone();
    assert_eq!(p.m.screen(), Some(Screen::Start));
    p.correct();
}

#[test]
fn an_attack_closes_what_covers_the_screen() {
    for on_phone in [false, true] {
        let place = for_sale();
        let mut p = attacked(place, 30);
        if on_phone {
            p.open_on_phone();
        } else {
            p.go(near(place, 3.0, 2.5), 0);
            p.press_prompt("PRODUCT SHELF");
            assert_eq!(p.m.screen(), Some(Screen::Piece(Thing::Shelf(0))));
        }
        p.game.minutes += 31;
        p.seconds(1.0);
        assert!(p.m.war().is_some());
        assert_eq!(p.m.screen().is_some(), on_phone);
        p.correct();
    }
}

#[test]
fn theirs_do_not_change_sides_while_they_arrive() {
    let place = for_sale();
    let mut p = attacked(place, 1);
    // The game puts them in the same group as the guards of the place.
    p.game.birth_side = GUARD_SIDE;
    p.game.minutes += 2;
    for _ in 0..200 {
        p.frames(3);
        assert!(p.game.people.iter().all(|x| x.task != Task::Fight(PLAYER) || x.side != PLAYER_SIDE), "{:?}", p.game.people);
    }
    let theirs: Vec<_> = p.game.people.iter().filter(|x| x.task == Task::Fight(PLAYER)).collect();
    assert!(!theirs.is_empty() && theirs.iter().all(|x| x.side == GUARD_SIDE), "{theirs:?}");
    p.correct();
}

fn attacked(place: usize, minutes: i64) -> Session {
    let mut p = Session::working(place);
    for w in [Some(4), Some(3), None] {
        p.member(Job::Guard, w);
    }
    p.seconds(15.0);
    p.g_mut().attack = Some(Attack { by: 1, place: place as u8, left: minutes, here: false });
    p
}

#[test]
fn an_attack_is_fought_in_front_of_the_player() {
    let place = for_sale();
    let mut p = attacked(place, 30);
    // At the headquarters, whoever has a gun drops their work and defends it.
    p.member(Job::Gather, Some(4));
    p.member(Job::Gather, None);
    p.seconds(15.0);
    assert!(p.game.icons.iter().any(|i| i.style == joaat("blip_style_objective")));
    p.game.minutes += 31;
    p.seconds(1.0);
    assert!(p.game.rings.iter().any(|r| r.1.contains("showed up at")), "{:?}", p.game.rings);
    assert!(p.m.war().is_some());
    let total = p.g().force(1, place as u8);
    p.seconds(10.0);
    assert_eq!(p.game.objectives.len(), 1, "{:?}", p.game.objectives);
    let theirs = |p: &Session| p.game.people.iter().filter(|x| x.task == Task::Fight(PLAYER)).count();
    assert!((1..=4).contains(&theirs(&p)), "{:#?}", p.game.log_text);
    assert!(p.game.people.iter().filter(|x| x.task == Task::Fight(PLAYER)).all(|x| x.guns.len() == 1 && x.side != PLAYER_SIDE));
    // The guards of the gang fight back, and the one who gathers with a gun.
    let ours = p.game.people.iter().filter(|x| x.side == PLAYER_SIDE && matches!(x.task, Task::Fight(t) if t != PLAYER)).count();
    assert_eq!(ours, 4, "{:#?}", p.game.people);
    assert_eq!(p.win(), total, "every one of them came");
    assert_eq!((p.g().owners[place], p.g().attack, p.game.objectives.len()), (OURS, None, 0));
    p.seconds(8.0);
    assert!(p.game.icons.iter().all(|i| is_crown(i.style) || is_job(i.style)), "{:?}", p.game.icons);
    assert!(p.game.of_mod().iter().filter(|x| x.side == PLAYER_SIDE).all(|x| !matches!(x.task, Task::Fight(_))), "back to their posts");
    p.correct();
}

#[test]
fn an_attack_far_from_the_player_ends_by_the_rules() {
    let place = for_sale();
    let mut p = attacked(place, 30);
    p.go(STREET, 0);
    p.seconds(3.0);
    assert_eq!(p.standing(), 0, "nobody stays in the world without the player");
    p.game.minutes += 31;
    p.seconds(30.0);
    assert!(p.m.war().is_none() && p.g().attack.is_some());
    p.seconds(40.0);
    assert_eq!(p.g().attack, None);
    p.correct();
}

/// Each gang has its way in the game, and the mod says nothing over it. Who looks out from cover only now and then is not told
/// again in the meantime, and whoever runs and gets away is one less.
#[test]
fn the_other_gangs_fight_and_run_their_own_way() {
    let place = for_sale();
    let mut p = attacked(place, 1);
    p.game.minutes += 2;
    p.seconds(12.0);
    let theirs = |p: &Session| p.game.people.iter().filter(|x| x.of_mod && x.task == Task::Fight(PLAYER)).map(|x| x.id).collect::<Vec<_>>();
    let all = theirs(&p);
    assert!(!all.is_empty(), "{:#?}", p.game.log_text);
    for x in p.game.people.iter().filter(|x| all.contains(&x.id)) {
        assert!(x.nature == FACTIONS[1].nature && x.ways.is_empty(), "{:X} {:?}", x.nature, x.ways);
    }
    let told = |p: &Session| p.game.people.iter().filter(|x| all.contains(&x.id)).map(|x| x.told).max().unwrap();
    let before = told(&p);
    p.seconds(28.0);
    assert!(told(&p) <= before + 2, "told {} times in 28 s", told(&p) - before);
    let left = p.m.war().unwrap().left();
    p.change(all[0], |x| x.task = Task::Flee);
    p.seconds(1.0);
    assert_eq!(p.m.war().unwrap().left(), left, "still near: may come back");
    p.seconds(20.0);
    assert_eq!(p.m.war().unwrap().left(), left - 1, "{:#?}", p.game.log_text);
    // The last ones run, and the fight is won all the same.
    for _ in 0..200 {
        theirs(&p).into_iter().for_each(|h| p.change(h, |x| x.task = Task::Flee));
        p.seconds(1.0);
    }
    assert!(p.m.war().is_none() && p.g().owners[place] == OURS, "{:#?}", p.game.log_text);
    p.correct();
}

/// What can go wrong in the middle of a fight: another save, the player dies, leaves, or the mission starts.
#[test]
fn a_fight_always_ends() {
    let place = for_sale();
    for case in 0..6 {
        let mut p = attacked(place, 1);
        p.game.minutes += 2;
        p.seconds(12.0);
        assert!(p.m.war().is_some() && p.g().attack.is_some_and(|a| a.here), "case {case}");
        match case {
            0 => {
                // Saved in the middle: it starts again, whole, and ends.
                p.seconds(6.0);
                p.load();
                p.seconds(10.0);
                assert!(p.m.war().is_some(), "case {case}: {:#?}", p.game.log_text);
                assert_eq!(p.game.objectives.iter().filter(|o| o.1.starts_with("Defend")).count(), 1, "the one of before goes away");
                p.win();
                assert_eq!(p.g().owners[place], OURS);
            }
            1 => {
                p.game.player_health = 0;
                p.seconds(1.0);
                assert!(p.m.war().is_none() && p.g().attack.is_none());
            }
            2 => {
                p.go(STREET, 0);
                p.seconds(40.0);
                assert!(p.m.war().is_none() && p.g().attack.is_none(), "{:#?}", p.game.log_text);
            }
            3 => {
                p.game.mission = true;
                p.seconds(2.0);
                assert!(p.m.war().is_none() && p.g().attack.is_none());
                assert_eq!(p.standing(), 0);
            }
            4 => {
                // Everybody of theirs vanishes, over and over: the mod does not wait forever.
                for _ in 0..60 {
                    let ids: Vec<u64> = p.game.people.iter().filter(|x| x.of_mod && x.side != PLAYER_SIDE).map(|x| x.id).collect();
                    ids.into_iter().for_each(|i| p.game.take_away(i));
                    p.seconds(0.5);
                }
                assert!(p.m.war().is_none(), "{:#?}", p.game.log_text);
            }
            _ => {
                // The ones who came fall, and the game makes no more.
                p.game.refuse_people = true;
                while p.kill_one() {
                    p.seconds(1.0);
                }
                p.seconds(120.0);
                assert!(p.m.war().is_none(), "{:#?}", p.game.log_text);
            }
        }
        assert!(p.game.objectives.is_empty(), "case {case}: {:?}", p.game.objectives);
        p.correct();
    }
}

#[test]
fn a_place_is_taken_by_force() {
    let place = of_a_gang();
    let mut p = Session::working(for_sale());
    for _ in 0..3 {
        p.member(Job::Guard, Some(4));
    }
    (0..3).for_each(|i| assert!(p.g_mut().follow(i, true)));
    p.seconds(10.0);
    p.go(near(place, 20.0, 0.0), 0);
    p.seconds(10.0);
    assert_eq!(p.standing(), 3, "who follows comes along: {:#?}", p.game.log_text);
    p.open_on_phone();
    p.choose(|a| *a == Act::Full(Screen::Places));
    p.seconds(1.5);
    p.choose(|a| *a == Act::Go(Screen::Place(place as u8)));
    let (cash, relation) = (p.g().cash, p.g().relations[0]);
    p.choose(|a| *a == Act::Attack(place as u8));
    assert!(p.m.war().is_some() && p.m.screen().is_none());
    // Whoever is of the gang stands the fight, and the police stays out of it.
    let ours: Vec<u32> = p.game.people.iter().filter(|x| x.of_mod && x.side == PLAYER_SIDE).map(|x| x.tough).collect();
    assert_eq!(ours, [5; 3]);
    p.game.wanted = true;
    p.seconds(1.0);
    assert!(!p.game.wanted && p.game.called_off == 1, "{:#?}", p.game.log_text);
    // The game's own guards of the place are part of its defense: with each one that falls, one less has to come.
    let left = p.m.war().unwrap().left();
    let guard = p.game.add_person(1234, near(place, 5.0, 0.0), 0.0, false);
    let change = |p: &mut Session, f: fn(&mut Person)| p.game.people.iter_mut().filter(|x| x.id == guard).for_each(f);
    change(&mut p, |x| x.side = 2_356_450_831);
    p.seconds(1.5);
    change(&mut p, |x| x.health = 0);
    p.seconds(1.5);
    assert_eq!(p.m.war().unwrap().left(), left - 1);
    assert!(p.win() > 0);
    assert_eq!((p.g().owners[place], p.g().relations[0]), (OURS, relation - 40));
    assert!(p.g().cash > cash);
    p.seconds(3.0);
    // Two crowns, and the three who go with the player.
    assert_eq!((p.game.icons.iter().filter(|i| is_crown(i.style)).count(), p.without_icon().len(), p.icons()), (2, 2, 5));
    p.correct();
}

#[test]
fn at_their_place_some_defend_it_and_one_comes_by_the_side() {
    let place = of_a_gang();
    let mut p = Session::working(for_sale());
    for i in 0..2 {
        p.member(Job::Guard, Some(4));
        p.g_mut().follow(i, true);
    }
    p.go(near(place, 12.0, 0.0), 0);
    p.seconds(10.0);
    p.open_on_phone();
    p.choose(|a| *a == Act::Full(Screen::Places));
    p.seconds(1.5);
    p.choose(|a| *a == Act::Go(Screen::Place(place as u8)));
    p.choose(|a| *a == Act::Attack(place as u8));
    p.seconds(12.0);
    let theirs = |p: &Session| p.game.people.iter().filter(|x| x.of_mod && x.side != PLAYER_SIDE).map(|x| (x.id, x.ground, x.style)).collect::<Vec<_>>();
    let first = theirs(&p);
    assert_eq!(first.len(), 4, "{:#?}", p.game.log_text);
    let defends: Vec<u64> = first.iter().filter(|x| x.1.is_some_and(|(c, r)| distance(c, PLACES[place].pos) < 0.1 && r == 14.0)).map(|x| x.0).collect();
    assert!(defends.len() == 2 && first.iter().filter(|x| x.2 == 0xB00D_18DF).count() == 1, "{first:X?}");
    // The player does not go to them: they come.
    p.seconds(50.0);
    assert!(theirs(&p).iter().all(|x| x.1.is_none()), "{:X?}", theirs(&p));
    assert!(p.win() > 0);
    p.correct();
}

#[test]
fn whoever_dies_leaves_the_gang_and_nothing_in_the_air() {
    let mut p = Session::working(for_sale());
    p.g_mut().stock.goods = [30, 0, 0];
    let keys = [p.member(Job::Gather, None), p.member(Job::Sell, None), p.member(Job::Gather, None)];
    let carried = |p: &Session| p.count("prop_am_toolbox_01a") + p.count("prop_am_jerrycan_01a");
    let mut seen = 0;
    for _ in 0..240 {
        p.seconds(0.5);
        seen = seen.max(carried(&p));
        if p.game.objects.iter().filter(|o| o.held_by.is_some()).count() >= 2 {
            break;
        }
    }
    assert!(seen >= 2, "they carry things: {:#?}", p.game.log_text);
    // One dies, one vanishes and one is sent away.
    let body = p.body(keys[0]).unwrap().id;
    p.game.people.iter_mut().filter(|x| x.id == body).for_each(|x| x.health = 0);
    p.seconds(1.0);
    // Most of the times they only get hurt, and rest away from the headquarters.
    if p.g().crew.len() == 3 {
        assert!(!p.g().crew[0].is_well() && p.game.messages.iter().any(|m| m.0.contains("got shot")), "{:?}", p.game.messages);
        p.g_mut().fire(0);
    } else {
        assert!(p.game.messages.iter().any(|m| m.0.contains("They killed")), "{:?}", p.game.messages);
    }
    p.g_mut().fire(0);
    p.seconds(3.0);
    let body = p.body(keys[2]).unwrap().id;
    p.game.take_away(body);
    p.seconds(0.5);
    p.g_mut().crew[0].job = Job::Idle;
    p.seconds(15.0);
    assert_eq!((carried(&p), p.standing() <= 3), (0, true), "{:#?}", p.game.objects);
    // The dead do not stay forever.
    p.go(STREET, 0);
    p.seconds(5.0);
    assert_eq!(p.standing(), 0, "{:#?}", p.game.people);
    p.correct();
}

#[test]
fn in_a_mission_the_gang_waits() {
    let mut p = Session::working(for_sale());
    p.g_mut().stock.goods = [30, 0, 0];
    let first = p.member(Job::Guard, Some(2));
    p.member(Job::Gather, None);
    p.seconds(30.0);
    assert!(p.standing() == 2 && !p.game.objects.is_empty());
    let (hour, material) = (p.g().minute, p.g().stock.material);
    p.game.mission = true;
    p.seconds(8.0);
    p.game.minutes += 180;
    p.seconds(8.0);
    assert_eq!((p.standing(), p.game.objects.len(), p.game.icons.len(), p.game.dots.len()), (0, 0, 0, 0), "{:#?}", p.game.objects);
    assert_eq!((p.g().minute, p.g().stock.material), (hour, material), "time stops for the gang");
    p.game.mission = false;
    p.seconds(30.0);
    assert!(p.standing() == 2 && p.body(first).is_some() && p.icons() == 1);
    p.correct();
}

#[test]
fn empty_cash_and_stock_never_go_below_zero() {
    let mut p = Session::working(for_sale());
    let g = p.g_mut();
    (g.cash, g.stock) = (0, Stock::default());
    g.owners = std::array::from_fn(|i| PLACES[i].owner);
    for job in [Job::Make, Job::Make, Job::Sell, Job::Guard, Job::Idle] {
        p.member(job, None);
    }
    p.seconds(10.0);
    assert_eq!((p.count(SHELF), p.count(DRUM), p.count("prop_am_weed_box_01a")), (1, 1, 0));
    // Without pay they leave, day after day, and whoever is open on the screen too.
    p.open_on_phone();
    p.page(Screen::Crew);
    p.page(Screen::Member(4));
    for _ in 0..12 {
        p.pass_hours(12);
        assert!(p.g().cash >= 0 && p.g().stock.material == 0);
    }
    assert_eq!((p.g().crew.len(), p.m.screen()), (0, Some(Screen::Crew)));
    p.put_phone_away();
    p.seconds(5.0);
    p.go(STREET, 0);
    p.seconds(5.0);
    assert_eq!(p.standing(), 0);
    p.correct();
}

#[test]
fn orders_come_from_the_phones_own_conversation() {
    let mut p = Session::working(for_sale());
    let key = p.member(Job::Guard, None);
    p.seconds(8.0);
    assert_eq!(p.game.contacts.values().next().unwrap(), &("Os Caras".to_string(), "1 person".to_string()), "{:#?}", p.game.log_text);
    assert_eq!(p.game.answers.len(), Order::ALL.len());
    p.game.chosen = Some(0);
    p.seconds(1.0);
    p.gather();
    assert!(p.g().crew[0].follows && p.body(key).unwrap().grouped);
    assert_eq!(p.game.answers.len(), Order::ALL.len(), "the answers go back after each choice");
    assert!(p.game.messages.last().unwrap().0.contains("on the way to you"), "{:?}", p.game.messages);
    p.game.chosen = Some(6);
    p.seconds(2.0);
    assert!(p.game.messages.last().unwrap().0.contains("Cash "), "{:?}", p.game.messages);
    p.game.chosen = Some(1);
    p.seconds(2.0);
    assert!(!p.g().crew[0].follows && !p.body(key).unwrap().grouped);
    // The phone may refuse the contact: the group goes on inside the app.
    let mut p = Session::new();
    p.game.no_contacts = true;
    p.seconds(1.0);
    p.g_mut().founded = true;
    p.member(Job::Guard, None);
    p.go(STREET, 0);
    p.seconds(90.0);
    p.open_on_phone();
    p.page(Screen::Group);
    p.choose(|a| *a == Act::Order(Order::Report));
    assert_eq!(p.m.menu().chat.len(), 2);
    p.game.log_text.retain(|r| !r.contains("phone_contact_add answered 7"));
    p.correct();
}

#[test]
fn vehicles_are_made_once_kept_and_sold() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.member(Job::Guard, None);
    p.seconds(10.0);
    p.go(near(place, 12.0, 0.0), 0);
    p.open_on_phone();
    p.page(Screen::Garage);
    p.page(Screen::ShopRides);
    p.choose(|a| *a == Act::BuyRide(0));
    assert_eq!(p.m.screen(), Some(Screen::Vehicle(0)));
    // Facing a wall it would be born inside of it and blow up.
    let me = p.game.player.unwrap();
    p.game.walls = vec![([me[0], me[1] + 5.0, me[2]], 1.5)];
    p.seconds(1.0);
    p.choose(|a| *a == Act::Park(0));
    p.seconds(3.0);
    assert_eq!((p.g().rides[0].spot, p.game.vehicles.len()), (None, 0));
    p.game.walls.clear();
    p.seconds(1.0);
    p.choose(|a| *a == Act::Park(0));
    p.put_phone_away();
    p.seconds(5.0);
    assert_eq!((p.game.vehicles.len(), p.m.cars().here()), (1, 1), "{:#?}", p.game.log_text);
    assert!(p.game.vehicles[0].awake, "it would hang in the air");
    assert!(p.game.vehicles[0].owned && !p.game.vehicles[0].stolen, "the police would come after it");
    // Taken for a drive: it is not made again, and it can be parked somewhere else of the ground of the gang.
    let out = near(place, 70.0, 30.0);
    (p.game.player_car, p.game.vehicles[0].driver, p.game.vehicles[0].pos) = (Some(p.game.vehicles[0].id), Some(PLAYER), out);
    p.go(out, 0);
    p.seconds(3.0);
    let before = p.g().rides[0].spot;
    p.open_on_phone();
    p.page(Screen::Garage);
    p.page(Screen::Vehicle(0));
    p.choose(|a| *a == Act::Park(0));
    assert!(p.g().rides[0].spot == before && p.m.message().is_some_and(|m| m.contains("territory")), "{:?}", p.m.message());
    p.put_phone_away();
    let to = near(place, -12.0, 9.0);
    (p.game.player_car, p.game.vehicles[0].driver, p.game.vehicles[0].pos) = (Some(p.game.vehicles[0].id), Some(PLAYER), to);
    p.go(to, 0);
    p.seconds(5.0);
    p.open_on_phone();
    p.page(Screen::Garage);
    p.page(Screen::Vehicle(0));
    p.choose(|a| *a == Act::Park(0));
    assert!(p.g().rides[0].spot.is_some_and(|s| (s.x - to[0]).abs() < 0.1), "{:?} {:?}", p.g().rides, p.m.message());
    p.put_phone_away();
    (p.game.player_car, p.game.vehicles[0].driver) = (None, None);
    p.seconds(5.0);
    assert_eq!(p.game.vehicles_made, 1);
    // Far and back: the game keeps it or not.
    p.go(STREET, 0);
    p.seconds(3.0);
    p.game.vehicles.clear();
    p.go(to, 0);
    p.seconds(6.0);
    assert_eq!((p.game.vehicles.len(), p.game.vehicles_made), (1, 2));
    // Sold: someone of the gang drives it away.
    let cash = p.g().cash;
    p.open_on_phone();
    p.page(Screen::Garage);
    p.page(Screen::Vehicle(0));
    p.choose(|a| matches!(a, Act::SellRide(0)));
    assert_eq!(p.g().rides.len(), 1, "asks first");
    p.choose(|a| matches!(a, Act::SellRide(0)));
    p.put_phone_away();
    assert!(p.g().rides.is_empty() && p.g().cash > cash);
    p.seconds(35.0);
    assert!(p.game.vehicles[0].drives && distance(p.game.vehicles[0].pos, to) > 100.0, "{:?}", p.game.vehicles);
    p.seconds(10.0);
    assert_eq!(p.game.vehicles_made, 2, "nothing of a sold one comes back");
    p.correct();
}

/// The yard of Slator Towing has a gate that does not open: the van drove into the fence and stayed there for good.
#[test]
fn a_sold_vehicle_that_cannot_get_out_leaves_when_nobody_is_looking() {
    let sell = |p: &mut Session, place: usize| {
        p.member(Job::Guard, None);
        let [x, y, z] = near(place, 14.0, 0.0);
        p.g_mut().rides.push(vicecrew_core::gang::Owned { ride: 0, spot: Some(Spot { x, y, z, heading: 0.0 }) });
        p.seconds(8.0);
        p.game.gates = true;
        p.open_on_phone();
        p.page(Screen::Garage);
        p.page(Screen::Vehicle(0));
        p.choose(|a| matches!(a, Act::SellRide(0)));
        p.choose(|a| matches!(a, Act::SellRide(0)));
        p.put_phone_away();
        p.seconds(18.0);
        assert!(p.game.vehicles[0].drives, "{:#?}", p.game.log_text);
        // Looking at it: it waits.
        p.game.heading = (-(x - PLACES[place].pos[0])).atan2(y - PLACES[place].pos[1]);
        p.seconds(30.0);
        assert!(distance(p.game.vehicles[0].pos, [x, y, z]) < 5.0, "never before the eyes of the player");
        [x, y, z]
    };
    let place = for_sale();
    let mut p = Session::working(place);
    let at = sell(&mut p, place);
    p.game.heading += std::f32::consts::PI;
    p.seconds(2.0);
    assert!(distance(p.game.vehicles[0].pos, at) > 200.0, "{:?} {:#?}", p.game.vehicles, p.game.log_text);
    p.seconds(10.0);
    assert_eq!((p.game.vehicles.len(), p.game.vehicles_made), (1, 1));
    p.correct();
    // The player took the wheel from whoever was driving: it stays with them.
    let mut p = Session::working(place);
    let at = sell(&mut p, place);
    (p.game.player_car, p.game.vehicles[0].driver, p.game.player) = (Some(p.game.vehicles[0].id), Some(PLAYER), Some(at));
    p.game.heading += std::f32::consts::PI;
    p.seconds(10.0);
    assert!(distance(p.game.vehicles[0].pos, at) < 5.0);
    p.correct();
}

#[test]
fn a_destroyed_vehicle_gives_way_to_another_next_to_the_wreck() {
    let place = for_sale();
    let mut p = Session::working(place);
    let [x, y, z] = near(place, 14.0, 0.0);
    p.g_mut().rides.push(vicecrew_core::gang::Owned { ride: 0, spot: Some(Spot { x, y, z, heading: 0.0 }) });
    p.seconds(5.0);
    assert_eq!((p.game.vehicles.len(), p.m.cars().here()), (1, 1));
    p.game.vehicles[0].health = 0;
    p.seconds(6.0);
    let v = &p.game.vehicles;
    assert_eq!((v.len(), p.m.cars().here()), (2, 1), "{:#?}", p.game.log_text);
    assert!(v[1].health > 0 && distance(v[0].pos, v[1].pos) > 3.4 && distance(v[1].pos, [x, y, z]) < 9.0, "{v:?}");
    p.seconds(10.0);
    assert_eq!(p.game.vehicles_made, 2);
    p.correct();
}

#[test]
fn whoever_takes_a_sold_vehicle_has_no_other_work() {
    let place = for_sale();
    let mut p = Session::working(place);
    let key = p.member(Job::Gather, None);
    let [x, y, z] = near(place, 25.0, 0.0);
    p.g_mut().rides.push(vicecrew_core::gang::Owned { ride: 0, spot: Some(Spot { x, y, z, heading: 0.0 }) });
    // Until they have something in hand.
    for _ in 0..200 {
        p.seconds(0.5);
        if p.game.objects.iter().any(|o| o.held_by.is_some()) {
            break;
        }
    }
    assert!(p.game.objects.iter().any(|o| o.held_by.is_some()), "{:#?}", p.game.log_text);
    p.open_on_phone();
    p.page(Screen::Garage);
    p.page(Screen::Vehicle(0));
    p.choose(|a| matches!(a, Act::SellRide(0)));
    p.choose(|a| matches!(a, Act::SellRide(0)));
    p.put_phone_away();
    for _ in 0..60 {
        p.seconds(0.5);
        let car = p.game.vehicles[0].clone();
        let x = p.body(key).unwrap();
        match car.driver {
            Some(d) => assert!(d == x.id && x.task == Task::Still, "{:?}", x.task),
            None => assert!(x.task == Task::RunTo(car.id, 2.0), "{:?} {car:?} {:?} {:#?}", x.task, x.pos, p.game.log_text.iter().rev().take(6).collect::<Vec<_>>()),
        }
        if car.drives && distance(car.pos, p.game.player.unwrap()) > 140.0 {
            break;
        }
    }
    assert!(p.game.vehicles[0].drives);
    assert!(p.game.objects.iter().all(|o| o.held_by.is_none()));
    p.seconds(12.0);
    assert_eq!(p.count("prop_am_jerrycan_01a"), 0, "what they carried is gone");
    p.correct();
}

#[test]
fn guns_and_vests_change_whoever_is_already_there() {
    let place = for_sale();
    let mut p = Session::working(place);
    let key = p.member(Job::Guard, Some(4));
    p.seconds(10.0);
    let x = p.body(key).unwrap().clone();
    assert_eq!((x.guns.as_slice(), x.whole), (&[WEAPONS[4].hash][..], 225));
    p.g_mut().crew[0].vest = true;
    p.seconds(0.5);
    let y = p.body(key).unwrap().clone();
    assert_eq!((y.id, y.whole - x.whole, y.health), (x.id, vicecrew_core::data::VEST, y.whole));
    // Without the gun they come back with nothing, when the player is not looking.
    p.g_mut().crew[0].weapon = None;
    let gate = p.g().gate.unwrap();
    p.game.heading = (-(gate.x - PLACES[place].pos[0])).atan2(gate.y - PLACES[place].pos[1]);
    p.seconds(3.0);
    assert_eq!(p.body(key).unwrap().id, x.id, "in front of the player nobody vanishes");
    p.game.heading += std::f32::consts::PI;
    p.seconds(8.0);
    let z = p.body(key).unwrap();
    assert!(z.id != x.id && z.guns.is_empty() && z.whole == y.whole, "{z:?}");
    assert_eq!(p.standing(), 1);
    p.correct();
}

#[test]
fn the_things_of_the_streets_stay_where_they_are() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.member(Job::Gather, None);
    p.member(Job::Sell, None);
    p.g_mut().stock.goods = [30, 0, 0];
    // One of each everywhere they go.
    let mut n = 0;
    for model in ["prop_am_jerrycan_01a", "prop_am_toolbox_01a"] {
        for (dx, dy) in [(3.0, 3.0), (4.0, 3.0), (2.0, 3.0), (8.0, -8.0), (9.0, -7.0), (7.0, -9.0)] {
            n += 1;
            p.game.objects.push(Object {
                id: 900 + n, model: mm3_64(model), pos: near(place, dx, dy), heading: 0.0, frozen: true, interior: 0, vanishes_at: i32::MAX, held_by: None, of_street: true, taken: false, moved_at: 0,
            });
        }
    }
    p.seconds(90.0);
    assert!(!p.game.erased_count.is_empty(), "they carry and put down");
    assert_eq!(p.game.objects.iter().filter(|o| o.of_street).count(), n as usize);
    p.correct();
}

#[test]
fn a_vehicle_the_game_does_not_have_leaves_the_shop() {
    let mut p = Session::new();
    p.game.lacks = vec![mm3_64(RIDES[2].model)];
    p.seconds(1.0);
    p.g_mut().founded = true;
    p.go(STREET, 0);
    p.seconds(8.0);
    p.open_on_phone();
    p.page(Screen::Shop);
    p.page(Screen::ShopRides);
    let rows = p.m.menu().rows(p.g());
    assert_eq!(rows.len(), RIDES.len() - 1);
    assert!(rows.iter().all(|r| r.act != Act::BuyRide(2)));
    p.correct();
}

#[test]
fn guns_of_the_locker_go_to_the_hand_and_come_back_if_there_is_no_room() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.g_mut().stock.guns[4] = 2;
    let shelf = p.g().spot(Thing::Shelf(0)).unwrap();
    p.g_mut().put(Thing::Guns, Some(Thing::Shelf(0).beside(shelf, Thing::Guns)));
    p.go(near(place, 4.6, 2.5), 0);
    p.seconds(3.0);
    assert_eq!(p.count("prop_am_guncase_03a"), 2, "a case for each gun");
    p.press_prompt("GUN LOCKER");
    assert_eq!(p.m.screen(), Some(Screen::Piece(Thing::Guns)));
    p.choose(|a| *a == Act::TakeGun(4));
    assert_eq!((p.g().stock.guns[4], p.game.player_guns.as_slice()), (1, &[WEAPONS[4].hash][..]));
    p.game.no_room_for_guns = true;
    p.choose(|a| *a == Act::TakeGun(4));
    assert_eq!((p.g().stock.guns[4], p.game.player_guns.len()), (1, 1));
    // Walking away closes it.
    p.go(near(place, 12.0, 2.5), 0);
    assert_eq!(p.m.screen(), None);
    p.correct();
}

#[test]
fn two_people_side_by_side_never_mix_up_what_they_carry() {
    let place = for_sale();
    let mut p = Session::working(place);
    let keys = [p.member(Job::Gather, None), p.member(Job::Gather, None)];
    p.go(near(place, 6.0, 4.0), 0);
    let mut carried = HashSet::new();
    for i in 0..1500 {
        p.seconds(0.2);
        // Half of the time one is on top of the other; in between they get some work done.
        if let ([Some(a), Some(b)], 0) = (keys.map(|k| p.body(k).map(|x| (x.id, x.pos))), i / 40 % 2) {
            p.game.people.iter_mut().filter(|x| x.id == b.0).for_each(|x| x.pos = a.1);
        }
        let held: Vec<u64> = p.game.objects.iter().filter_map(|o| o.held_by).collect();
        assert!(held.iter().all(|h| held.iter().filter(|x| *x == h).count() == 1), "{held:?} {:#?}", p.game.log_text);
        carried.extend(held);
    }
    assert_eq!(carried.len(), 2, "both work");
    p.correct();
}

#[test]
fn the_back_that_closes_a_screen_does_not_make_the_character_crouch() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.go(near(place, 3.0, 2.5), 0);
    p.seconds(3.0);
    let back = p.game.back_key;
    for _ in 0..2 {
        p.press_prompt("PRODUCT SHELF");
        assert_eq!(p.m.screen(), Some(Screen::Piece(Thing::Shelf(0))));
        p.key(back);
        assert_eq!(p.m.screen(), None);
        p.seconds(1.0);
        assert_eq!(p.game.crouches, 0);
    }
    // Then the key is the game's again.
    p.key(back);
    p.seconds(0.5);
    assert_eq!(p.game.crouches, 1);
    p.correct();
}

#[test]
fn talking_to_someone_changes_what_they_do() {
    // One in seven dies instead of going down, and that closes the page in another way.
    for _ in 0..3 {
        let mut p = Session::working(for_sale());
        let key = p.member(Job::Idle, None);
        p.seconds(20.0);
        let id = p.body(key).unwrap().id;
        p.face(id);
        assert_eq!(p.options(), ["Come with me", "Talk"]);
        p.press_option("Talk");
        p.stop_facing();
        assert_eq!(p.m.screen(), Some(Screen::Talk(0)));
        p.choose(|a| *a == Act::Follow(0));
        assert!(p.g().crew[0].follows);
        // They die with the page open: it closes, and the game gets its buttons back.
        let body = p.body(key).unwrap().id;
        p.game.people.iter_mut().filter(|x| x.id == body).for_each(|x| x.health = 0);
        p.seconds(1.0);
        assert!(p.m.screen().is_none() && p.g().crew.first().is_none_or(|m| !m.is_well()), "{:?}", p.m.screen());
        p.game.disabled = 0;
        p.seconds(1.0);
        assert_eq!(p.game.disabled, 0);
        p.correct();
    }
}

#[test]
fn who_is_hired_comes_along_and_keeps_the_icon_and_the_options() {
    // By each of the ways the game has of saying who is faced, and by none of them.
    for by in [FACED, TARGETED, 0] {
        let mut p = Session::new();
        p.game.faced_by = by;
        p.seconds(1.0);
        p.go(STREET, 0);
        let g = p.g_mut();
        (g.founded, g.name) = (true, "Os Caras".into());
        // A wide street in front of the player: nobody waits on it.
        p.game.roads = vec![(STREET, 35.0)];
        p.open_on_phone();
        p.page(Screen::Crew);
        p.choose(|a| *a == Act::Scout);
        p.put_phone_away();
        p.seconds(20.0);
        let waiting: Vec<V3> = p.game.of_mod().iter().map(|x| x.pos).collect();
        assert_eq!(waiting.len(), 3, "{:#?}", p.game.log_text);
        assert!(waiting.iter().all(|q| distance(*q, STREET) > 35.0), "on the road: {waiting:?}");
        // On their own feet: nobody leans on what is not there.
        assert!(p.game.of_mod().iter().all(|x| !x.gesture));
        let (to, first) = (waiting[0], p.game.of_mod()[0].id);
        p.face(first);
        assert_eq!(p.options().len(), 1);
        p.press_option("Recruit");
        p.stop_facing();
        p.gather();
        let key = key_of(&p.g().crew[0]);
        let name = p.g().crew[0].call().to_string();
        let id = p.body(key).unwrap().id;
        assert!(!p.body(key).unwrap().gesture);
        p.seconds(1.0);
        let first = p.icon_of(&name).expect("no icon for them").0;
        // They walk with the player, with the same icon and the same options the whole way, and nothing over their heads.
        for n in 1..=6 {
            p.walk([to[0] + 20.0 * n as f32, to[1], to[2]], 4.0);
            assert!(distance(p.body(key).unwrap().pos, p.game.player.unwrap()) < 12.0, "{:#?}", p.game.log_text);
            let icon = p.icon_of(&name).expect("no icon for them");
            assert!(icon.0 == first && distance(icon.1, p.body(key).unwrap().pos) < 3.0, "{icon:?}");
            assert!(p.game.dots.is_empty() && p.game.options.is_empty());
            p.look_at(id);
            assert_eq!(p.options(), ["Stay here", "Talk"], "{:#?}", p.game.log_text);
            // With the name they have, and only while they are the one.
            assert!(STRANGER.iter().all(|k| p.game.overridden.get(k) == Some(&name)), "{:?}", p.game.overridden);
            p.stop_facing();
            assert!(STRANGER.iter().all(|k| !p.game.overridden.contains_key(k)));
        }
        p.look_at(id);
        p.press_option("Talk");
        p.stop_facing();
        assert_eq!(p.m.screen(), Some(Screen::Talk(0)));
        p.key(BACK);
        // Staying is one press away, and coming again too.
        p.look_at(id);
        p.press_option("Stay here");
        p.stop_facing();
        assert!(!p.g().crew[0].follows);
        // Right there, with the icon, while the player goes around.
        let there = p.body(key).unwrap().pos;
        p.walk([there[0], there[1] + 60.0, there[2]], 4.0);
        p.seconds(5.0);
        assert!(distance(p.body(key).unwrap().pos, there) < 2.0 && p.icon_of(&name).is_some(), "{:#?}", p.game.log_text);
        p.walk([there[0], there[1] + 3.0, there[2]], 4.0);
        p.look_at(id);
        assert_eq!(p.options(), ["Come with me", "Talk"]);
        p.press_option("Come with me");
        p.stop_facing();
        assert!(p.g().crew[0].follows);
        // Left behind, they go home by themselves.
        p.look_at(id);
        p.press_option("Stay here");
        p.stop_facing();
        p.go([there[0], there[1] + 400.0, there[2]], 0);
        p.seconds(5.0);
        assert!(p.body(key).is_none() && p.icon_of(&name).is_none(), "{:#?}", p.game.log_text);
        p.correct();
    }
}

#[test]
fn whoever_was_at_work_leaves_the_gesture_to_come_along() {
    // With a gesture that ends by itself, and with one that only ends when it is cut.
    for long in [false, true] {
        let mut p = Session::working(for_sale());
        let key = p.member(Job::Guard, None);
        p.seconds(20.0);
        assert!(p.body(key).unwrap().gesture, "the first guard has the arms crossed");
        p.game.long_gestures = long;
        let id = p.body(key).unwrap().id;
        p.face(id);
        p.press_option("Come with me");
        p.stop_facing();
        p.gather();
        let me = p.game.player.unwrap();
        p.walk([me[0] + 30.0, me[1], me[2]], 3.0);
        p.gather();
        assert!(!p.body(key).unwrap().gesture);
        assert_eq!(p.log_text("is still in the gesture: cut"), long as usize, "{:#?}", p.game.log_text);
        p.correct();
    }
}

#[test]
fn the_options_only_come_up_for_who_is_faced_with_the_button_held() {
    let mut p = Session::working(for_sale());
    let keys = [p.member(Job::Guard, None), p.member(Job::Guard, None)];
    p.seconds(20.0);
    let [a, b] = keys.map(|k| p.body(k).unwrap().id);
    p.face(a);
    assert_eq!(p.options().len(), 2, "{:#?}", p.game.log_text);
    // Above the ones of the game, and in the order of the keys.
    assert!(p.game.options.iter().all(|o| o.above >= 4));
    assert_eq!(p.game.options.iter().map(|o| o.action).collect::<Vec<_>>(), OPTION_KEYS);
    // Someone of the streets: the options are only the ones of the game.
    let at = p.body(keys[0]).unwrap().pos;
    let other = p.game.add_person(1234, [at[0], at[1] + 1.0, at[2]], 0.0, false);
    p.game.faced = Some(other);
    p.seconds(1.0);
    assert!(p.options().is_empty());
    // From one to the other.
    p.look_at(b);
    let me = p.game.player.unwrap();
    assert_eq!(p.options().len(), if distance(p.body(keys[1]).unwrap().pos, me) < 9.0 { 2 } else { 0 });
    // The button up.
    p.look_at(a);
    p.game.aims = false;
    p.frames(4);
    assert!(p.game.options.is_empty());
    // Far away.
    p.game.aims = true;
    let gate = p.game.player.unwrap();
    p.go([gate[0] + 14.0, gate[1], gate[2]], 0);
    p.look_at(a);
    assert!(p.game.options.is_empty());
    // The game takes them away over and over: the mod does not fill the list, nor stops.
    p.face(a);
    p.game.drops_options = true;
    p.seconds(5.0);
    p.game.drops_options = false;
    p.seconds(2.0);
    assert_eq!(p.options().len(), 2);
    // A page of the mod, the wheel, a fight: nothing is asked of anybody.
    p.open_on_phone();
    assert!(p.game.options.is_empty());
    p.put_phone_away();
    p.drive();
    p.seconds(1.0);
    assert!(p.game.options.is_empty());
    p.stop_facing();
    p.correct();
}

/// Seen in the game: told to come from far away, someone took a bus of the street and drove it to the player.
#[test]
fn nobody_comes_in_a_vehicle_of_the_street() {
    let mut p = Session::at(for_sale());
    let keys = [p.member(Job::Guard, None), p.member(Job::Idle, None)];
    (0..2).for_each(|i| assert!(p.g_mut().follow(i, true)));
    p.go(STREET, 0);
    p.gather();
    // Even if the game puts them in one, at the wheel or not, they leave it and go on on foot.
    let bus = 2 * PEOPLE + 800_000;
    let at = p.body(keys[0]).unwrap().pos;
    p.game.vehicles.push(Vehicle { id: bus, model: 9, pos: at, health: 1000, driver: None, drives: false, after: None, class: 1, lock: 1, lights: false, stolen: true, owned: false, awake: true });
    let id = p.body(keys[0]).unwrap().id;
    p.game.people.iter_mut().filter(|x| x.id == id).for_each(|x| (x.seat, x.task) = (Some((bus, 0)), Task::Still));
    p.seconds(6.0);
    assert_eq!(p.body(keys[0]).unwrap().seat, None, "{:#?}", p.game.log_text);
    p.walk([70.0, 0.0, 30.0], 3.0);
    p.gather();
    // The same at the headquarters.
    let place = for_sale();
    let mut p = Session::working(place);
    let key = p.member(Job::Guard, None);
    p.seconds(20.0);
    let (id, at) = p.body(key).map(|x| (x.id, x.pos)).unwrap();
    p.game.vehicles.push(Vehicle { id: bus, model: 9, pos: [at[0] + 9.0, at[1], at[2]], health: 1000, driver: None, drives: false, after: None, class: 1, lock: 1, lights: false, stolen: true, owned: false, awake: true });
    p.game.people.iter_mut().filter(|x| x.id == id).for_each(|x| (x.seat, x.gesture, x.task) = (Some((bus, 0)), false, Task::Still));
    p.seconds(30.0);
    let x = p.body(key).unwrap();
    assert!(x.seat.is_none() && distance(x.pos, at) < 2.0, "{x:?} {at:?} {:#?}", p.game.log_text);
    p.correct();
}

/// Seen in the game: who survived a fight came back with another face.
#[test]
fn everyone_keeps_their_face_and_clothes() {
    let mut p = Session::working(for_sale());
    let keys = [p.member(Job::Guard, None), p.member(Job::Guard, None), p.member(Job::Idle, None)];
    p.seconds(20.0);
    let wears = |p: &Session| keys.map(|k| p.body(k).map_or(0, |x| x.outfit));
    let first = wears(&p);
    assert!(first.iter().all(|o| *o != 0));
    assert_eq!([0, 1, 2].map(|i| p.g().crew[i].outfit), first);
    let id = |p: &Session| keys.map(|k| p.body(k).unwrap().id);
    let mut before = id(&p);
    for case in 0..4 {
        match case {
            // They leave with the player far away, and come back.
            0 | 1 => {
                let home = p.game.player.unwrap();
                p.go(STREET, 0);
                p.seconds(5.0);
                assert_eq!((p.standing(), p.game.clothes.len()), (0, 0), "the clothes go with them");
                p.go(home, 0);
            }
            2 => p.load(),
            _ => p = p.reload(true),
        }
        p.seconds(25.0);
        assert!(id(&p).iter().zip(before).all(|(a, b)| *a != b), "they are made again");
        assert_eq!(wears(&p), first, "case {case}: {:#?}", p.game.log_text);
        before = id(&p);
    }
    // Who is hired joins with the face they had on the street.
    p.go(STREET, 0);
    p.game.wallet = 50_000;
    p.open_on_phone();
    p.page(Screen::Crew);
    p.choose(|a| *a == Act::Scout);
    p.put_phone_away();
    p.seconds(20.0);
    let (new, face) = p.game.of_mod().first().map(|x| (x.id, x.outfit)).unwrap();
    p.face(new);
    p.press_option("Recruit");
    p.stop_facing();
    assert_eq!(p.g().crew.last().unwrap().outfit, face);
    p.correct();
}

/// Seen in the game: in an apartment, a piece came on top of the table that was in front of the player.
#[test]
fn what_is_placed_stands_on_the_floor_and_goes_up_and_down_with_it() {
    let place = for_sale();
    let mut p = Session::working(place);
    let me = near(place, 6.0, 0.0);
    p.go(me, 0);
    p.game.heading = 0.0;
    p.g_mut().put(Thing::Shelf(0), None);
    let floor = me[2] - 1.0;
    // A table in front of the player, and beyond it a step up.
    p.game.solids = vec![(-1e6, 1e6, floor), (me[1] + 1.5, me[1] + 2.9, floor + 0.75), (me[1] + 3.2, 1e6, floor + 0.3)];
    let place_it = |p: &mut Session, taps: usize, rest: f32| {
        p.pick_up(Act::Put(Thing::Shelf(0)));
        p.seconds(3.0);
        assert!(p.m.is_placing());
        for _ in 0..taps {
            p.key(TOP);
            p.seconds(rest);
        }
        p.key(ENTER);
        p.seconds(4.0);
        p.g().spot(Thing::Shelf(0)).unwrap()
    };
    // There is no room in front of the player with the table there: it begins beside it, on the floor.
    let first = place_it(&mut p, 0, 0.0);
    let reaches = Thing::Shelf(0).size()[1];
    assert!((first.z - floor).abs() < 0.01 && (first.x - me[0]).hypot(first.y - me[1]) < 4.0, "{first:?}, floor {floor}");
    assert!((-1..=1).all(|i| !(1.5..2.9).contains(&(first.moved(i as f32 * reaches, 0.0).y - me[1]))), "{first:?} is in the table at {me:?}");
    p.g_mut().put(Thing::Shelf(0), Some(Spot { x: me[0], y: me[1] + 2.2, z: floor, heading: 0.0 }));
    let first = place_it(&mut p, 0, 0.0);
    // One press at a time it goes ten centimeters; in a row, faster and faster.
    let slow = place_it(&mut p, 5, 0.5);
    assert!((slow.y - first.y - 0.5).abs() < 0.01 && (slow.z - floor).abs() < 0.01, "{slow:?}");
    let fast = place_it(&mut p, 10, 0.0);
    assert!(fast.y - slow.y > 1.3 && (fast.z - floor - 0.3).abs() < 0.01, "{fast:?}");
    p.correct();
}

/// Told to place everything, the player only accepts: each piece begins with its back to the wall, next to the last one. A door
/// in the way stays free, and the row turns the corner.
#[test]
fn a_row_of_furniture_goes_along_the_wall_and_around_the_corner() {
    let place = for_sale();
    let mut p = Session::at(place);
    let me = near(place, 0.0, 0.0);
    let at = |x: f32, y: f32| [me[0] + x, me[1] + y];
    // To the north, a wall with a door 1 m wide in it, and to the east another one.
    let door = [me[0] + 2.0, me[0] + 3.0];
    p.game.faces = vec![[at(-3.0, 2.0), at(2.0, 2.0)], [at(3.0, 2.0), at(6.0, 2.0)], [at(6.0, 2.0), at(6.0, -14.0)]];
    p.game.heading = 0.1;
    p.go(me, 0);
    p.pick_up(Act::PutAll);
    p.seconds(3.0);
    let all: Vec<Thing> = p.g().unplaced().collect();
    assert_eq!((all.len(), p.m.is_placing()), (7, true));
    for (i, thing) in all.iter().enumerate() {
        let said = format!("{} · {} of 7", thing.title(), i + 1);
        assert!(p.game.subtitles.iter().any(|s| s.contains(&said)), "{said}: {:?}", p.game.subtitles);
        p.key(ENTER);
        p.seconds(0.2);
        assert_eq!((p.g().placed().count(), p.m.is_placing()), (i + 1, i < 6), "{thing:?} {:#?}", p.game.log_text);
    }
    assert!(p.game.subtitles.iter().any(|s| s.contains("Everything is in its place")), "{:?}", p.game.subtitles);
    let row: Vec<(Thing, Spot)> = p.g().placed().collect();
    let mut on = [0; 2];
    for (i, (thing, s)) in row.iter().enumerate() {
        let [left, right, back, _] = thing.size();
        let north = s.heading.sin().abs() < 0.01 && s.heading.cos() > 0.9;
        let to_wall = if north { me[1] + 2.0 - s.y } else { me[0] + 6.0 - s.x };
        assert!(north || s.heading.sin() < -0.99, "{thing:?} {s:?}");
        assert!((to_wall - back - 0.02).abs() < 0.005, "{thing:?} is {to_wall} m from its wall");
        assert!(!north || s.x + right < door[0] + 0.05 || s.x - left > door[1] - 0.05, "{thing:?} covers the door: {s:?}");
        assert!(row[..i].iter().all(|(t, q)| !thing.overlaps(*s, *t, *q)), "{thing:?} goes into another one");
        assert!((s.z - (me[2] - 1.0)).abs() < 0.05, "{thing:?} is not on the floor");
        on[north as usize] += 1;
    }
    assert!(on[0] >= 2 && on[1] >= 2, "both walls are used: {on:?}");
    p.seconds(20.0);
    assert_eq!(p.m.props_ready(), p.game.objects.len());
    p.correct();
}

/// Without a wall the row goes on in the open with what does not hang, and canceling keeps what already has its place.
#[test]
fn a_row_can_be_left_in_the_middle() {
    let place = for_sale();
    let mut p = Session::at(place);
    p.go(near(place, 0.0, 0.0), 0);
    p.pick_up(Act::PutAll);
    p.seconds(3.0);
    for _ in 0..3 {
        p.key(ENTER);
        p.seconds(0.5);
    }
    assert!(p.m.is_placing());
    p.key(BACK);
    p.seconds(0.5);
    let placed: Vec<Thing> = p.g().placed().map(|x| x.0).collect();
    assert_eq!((p.m.is_placing(), placed), (false, vec![Thing::Safe, Thing::Guns, Thing::Shelf(0)]));
    p.seconds(8.0);
    assert_eq!(p.m.props_ready(), p.game.objects.len());
    // The ones that are left, and only them.
    p.pick_up(Act::PutAll);
    p.seconds(3.0);
    assert!(p.game.subtitles.iter().any(|s| s.contains("Material drums · 1 of 4")), "{:?}", p.game.subtitles);
    p.key(ENTER);
    p.seconds(0.3);
    p.key(ENTER);
    p.seconds(0.3);
    // What hangs needs a wall: the row ends, and says where the rest goes.
    let left: Vec<Thing> = p.g().unplaced().collect();
    assert_eq!((p.m.is_placing(), left), (false, vec![Thing::Keys, Thing::Gear]));
    assert!(p.game.subtitles.last().unwrap().contains("The rest goes in another part"), "{:?}", p.game.subtitles);
    p.pick_up(Act::PutAll);
    p.seconds(3.0);
    assert!(!p.m.is_placing() && p.game.subtitles.last().unwrap().contains("No more room here"), "{:?}", p.game.subtitles);
    // By hand it goes anywhere, but it only stays on a wall.
    let me = p.game.player.unwrap();
    (p.game.heading, p.game.gaze) = (0.0, None);
    Thing::ALL.iter().for_each(|t| p.g_mut().put(*t, None));
    p.pick_up(Act::Put(Thing::Keys));
    p.seconds(3.0);
    p.key(ENTER);
    p.seconds(0.3);
    assert!(p.m.is_placing() && p.game.subtitles.last().unwrap().contains("hangs on a wall"), "{:?}", p.game.subtitles);
    let keys = near(place, 0.0, 2.4);
    p.game.faces = vec![[[me[0] - 6.0, keys[1]], [me[0] + 6.0, keys[1]]]];
    p.key(ENTER);
    p.seconds(0.3);
    let s = p.g().spot(Thing::Keys).expect("there is a wall now");
    assert!(!p.m.is_placing() && (s.y - keys[1] + 0.02).abs() < 0.01, "{s:?}, the wall at {keys:?}");
    p.correct();
}

/// Placed one by one from the same place, with a wall in front and without one, no piece begins inside another.
#[test]
fn a_piece_never_begins_inside_another_one() {
    let place = for_sale();
    let mut p = Session::at(place);
    let me = near(place, 0.0, 0.0);
    p.go(me, 0);
    for wall in [Some(2.0), None, Some(1.2)] {
        p.game.faces = wall.map(|y| [[me[0] - 9.0, me[1] + y], [me[0] + 9.0, me[1] + y]]).into_iter().collect();
        let all: Vec<Thing> = p.g().furniture().collect();
        all.iter().for_each(|t| p.g_mut().put(*t, None));
        for thing in all.into_iter().rev().filter(|t| wall.is_some() || !t.hangs()) {
            p.pick_up(Act::Put(thing));
            p.seconds(3.0);
            p.key(ENTER);
            p.seconds(0.5);
            let s = p.g().spot(thing).unwrap();
            assert!(p.g().placed().all(|(t, q)| t == thing || !thing.overlaps(s, t, q)), "{wall:?}: {thing:?} goes into another one, at {s:?}: {:?}", p.g().placed().collect::<Vec<_>>());
            assert!(wall.is_none_or(|y| s.y < me[1] + y), "{thing:?} is behind the wall");
        }
    }
    // A toolbox against the wall, low and narrow, is not left under a wide shelf.
    Thing::ALL.iter().for_each(|t| p.g_mut().put(*t, None));
    p.go(me, 0);
    (p.game.heading, p.game.gaze) = (0.0, None);
    p.game.faces = vec![[[me[0] - 9.0, me[1] + 2.0], [me[0] + 9.0, me[1] + 2.0]]];
    p.game.boxes = vec![([me[0] + 0.75, me[1] + 1.7, me[2] - 1.0], [me[0] + 1.05, me[1] + 1.98, me[2] - 0.55], 16)];
    p.pick_up(Act::Put(Thing::Shelf(0)));
    p.seconds(3.0);
    p.key(ENTER);
    p.seconds(0.5);
    let (s, half) = (p.g().spot(Thing::Shelf(0)).unwrap(), Thing::Shelf(0).size()[0]);
    assert!((s.y - me[1] - 2.0).abs() < 0.05 && (s.x + half < me[0] + 0.75 || s.x - half > me[0] + 1.05), "{s:?} is over the toolbox at {me:?}");
    p.game.boxes.clear();
    // A column has no room for a back, and nothing begins hidden behind it.
    (p.game.heading, p.game.gaze) = (0.0, None);
    p.go(me, 0);
    p.game.faces = vec![[[me[0] - 0.15, me[1] + 1.0], [me[0] + 0.65, me[1] + 1.0]]];
    Thing::ALL.iter().for_each(|t| p.g_mut().put(*t, None));
    p.pick_up(Act::Put(Thing::Drums));
    p.seconds(3.0);
    p.key(ENTER);
    p.seconds(0.5);
    let s = p.g().spot(Thing::Drums).unwrap();
    let front = s.moved(0.0, -Thing::Drums.size()[3]);
    let way = (front.x - me[0]) / (front.y - me[1]);
    assert!(s.y < me[1] || !(-0.15..0.65).contains(&way), "{s:?} is behind the column at {me:?}");
    p.correct();
}

#[test]
fn a_piece_almost_at_the_wall_goes_against_it() {
    let place = for_sale();
    let mut p = Session::at(place);
    let me = near(place, 0.0, 0.0);
    p.game.faces = vec![[[me[0] - 9.0, me[1] + 2.5], [me[0] + 9.0, me[1] + 2.5]]];
    p.go(me, 0);
    for (steps, gap) in [(0, 0.02), (1, 0.02), (4, 0.42)] {
        p.g_mut().put(Thing::Safe, None);
        p.pick_up(Act::Put(Thing::Safe));
        p.seconds(3.0);
        for _ in 0..steps {
            p.key(BOTTOM);
            p.seconds(0.5);
        }
        p.key(ENTER);
        p.seconds(0.5);
        let s = p.g().spot(Thing::Safe).unwrap();
        let far = me[1] + 2.5 - s.y - Thing::Safe.size()[2];
        assert!((far - gap).abs() < 0.03, "{steps} steps: {far} m from the wall");
    }
    p.correct();
}

/// They all answer to the same key: next to the player, only the closest one has its button.
#[test]
fn only_the_closest_piece_has_its_button() {
    let place = for_sale();
    let mut p = Session::at(place);
    p.furnish(place);
    p.go(near(place, -7.0, 2.4), 0);
    let near_me = |p: &Session| {
        let me = p.game.player.unwrap();
        p.game.dots.iter().filter(|d| distance(d.pos, me) < 2.4).map(|d| d.text.clone()).collect::<Vec<_>>()
    };
    let mut seen = Vec::new();
    for step in 0..78 {
        p.game.player = Some(near(place, -7.0 + step as f32 * 0.25, 2.4));
        p.seconds(0.5);
        let now = near_me(&p);
        assert!(now.len() <= 1, "{now:?}");
        assert!(p.game.dots.len() > 1, "the far ones still show where they are");
        if let Some(name) = now.first().filter(|n| seen.last() != Some(*n)) {
            seen.push(name.clone());
        }
    }
    let names: Vec<String> = p.g().placed().map(|(t, _)| p.g().name_of(t).to_uppercase()).collect();
    assert_eq!(seen, names, "each one in its turn");
    // Between two of them the button does not go from one to the other at every step.
    let [a, b] = [Thing::Safe, Thing::Guns].map(|t| p.g().spot(t).unwrap());
    let middle = (a.x + b.x) / 2.0;
    p.game.player = Some([middle - 0.05, a.y - 1.6, a.z + 1.0]);
    p.seconds(1.0);
    let first = near_me(&p);
    for i in 0..10 {
        p.game.player = Some([middle + if i % 2 == 0 { 0.05 } else { -0.05 }, a.y - 1.6, a.z + 1.0]);
        p.seconds(0.5);
        assert_eq!(near_me(&p), first);
    }
    p.correct();
}

/// Seen in the game: it offered to open the box of first aid, with the same key of the locker.
#[test]
fn the_game_does_not_offer_to_open_the_box_of_first_aid() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.g_mut().put(Thing::Gear, Some(Spot { x: PLACES[place].pos[0] - 2.0, y: PLACES[place].pos[1] + 4.0, z: PLACES[place].pos[2] - 1.0, heading: 0.0 }));
    p.seconds(10.0);
    for _ in 0..2 {
        let boxes: Vec<u64> = p.game.objects.iter().filter(|o| o.model == mm3_64(FIRST_AID)).map(|o| o.id).collect();
        assert!(boxes.len() == 1 && p.game.emptied.contains(&boxes[0]), "{boxes:?} {:?}", p.game.emptied);
        assert_eq!(p.game.emptied.len(), 1, "only the box");
        // The one a new load of the mod finds there too.
        p.game.emptied.clear();
        p = p.reload(false);
        p.seconds(10.0);
    }
    p.correct();
}

/// Seen in the game, in a warehouse: the player had a wall right behind and the row went into a raised floor, through the
/// boxes that were leaning against the wall.
#[test]
fn a_row_goes_around_what_is_in_the_way() {
    let place = for_sale();
    let mut p = Session::at(place);
    let me = near(place, 0.0, 0.0);
    let floor = me[2] - 1.0;
    let at = |x: f32, y: f32| [me[0] + x, me[1] + y];
    // The wall is to the north, with a box, a ladder and drums leaning on it. To the east the floor goes up, and the room ends to
    // the south. To the west there is a car.
    p.game.faces = vec![[at(-4.0, 2.6), at(7.0, 2.6)], [at(-4.0, -3.6), at(7.0, -3.6)], [at(-4.0, 2.6), at(-4.0, -3.6)]];
    let thing = |x: [f32; 2], y: [f32; 2], up: f32, kind: u64| ([me[0] + x[0], me[1] + y[0], floor], [me[0] + x[1], me[1] + y[1], floor + up], kind);
    let boxes = [thing([-1.4, -0.7], [1.9, 2.5], 0.6, 16), thing([0.5, 0.56], [2.2, 2.58], 2.4, 16), thing([2.2, 3.4], [1.6, 2.5], 0.95, 16), thing([3.6, 9.0], [-5.0, 2.6], 1.22, 1), thing([-3.9, -2.2], [-3.5, 0.2], 1.5, 2)];
    p.game.boxes = boxes.to_vec();
    p.game.heading = 5.34;
    p.go(me, 0);
    (p.g_mut().shelves, p.g_mut().benches) = (4, 2);
    p.pick_up(Act::PutAll);
    p.seconds(3.0);
    let total = p.g().unplaced().count();
    assert_eq!(total, 11);
    for _ in 0..total {
        p.key(ENTER);
        p.seconds(0.3);
    }
    assert!(p.game.lines[1] < 400, "{} looks at once", p.game.lines[1]);
    // Not all of them fit without closing the way: the row ends before, and says so.
    assert!(!p.m.is_placing() && p.game.subtitles.last().unwrap().contains("No more room here"), "{:?}", p.game.subtitles);
    let row: Vec<(Thing, Spot)> = p.g().placed().collect();
    assert!((6..total).contains(&row.len()), "{} of {total}", row.len());
    let mut by_wall = 0;
    for (i, (thing, s)) in row.iter().enumerate() {
        let [left, right, back, front] = thing.size();
        for (low, high, _) in boxes {
            for k in 0..=20 {
                for y in [-front, (back - front) / 2.0, back - 0.05] {
                    let q = s.moved(-left + (left + right) * k as f32 / 20.0, y);
                    assert!(!(low[0]..high[0]).contains(&q.x) || !(low[1]..high[1]).contains(&q.y), "{thing:?} at {s:?} is inside of what goes from {low:?} to {high:?}");
                }
            }
        }
        assert!(row[..i].iter().all(|(t, q)| !thing.crowds(*s, *t, *q)), "{thing:?} is in the way of another one");
        assert!((s.z - floor).abs() < 0.05 && s.y < me[1] + 2.6 && s.y > me[1] - 3.6 && s.x > me[0] - 4.0, "{thing:?} left the room: {s:?}");
        let to_wall = |line: f32, q: f32| ((line - q).abs() - back - 0.02).abs() < 0.01;
        by_wall += (to_wall(me[1] + 2.6, s.y) || to_wall(me[1] - 3.6, s.y) || to_wall(me[0] - 4.0, s.x)) as usize;
    }
    assert!(by_wall + 1 >= row.len(), "only {by_wall} of {} against a wall: {row:?}", row.len());
    p.correct();
}

/// Seen in the game: with the phone in the hand the player turns, and the camera does not.
#[test]
fn a_piece_begins_where_the_camera_looks_and_up_is_away_from_it() {
    let place = for_sale();
    let mut p = Session::working(place);
    let me = near(place, 6.0, 0.0);
    p.go(me, 0);
    use std::f32::consts::{FRAC_PI_2, PI};
    p.game.heading = 0.0;
    p.game.gaze = Some(PI);
    p.g_mut().put(Thing::Safe, None);
    p.pick_up(Act::Put(Thing::Safe));
    p.seconds(3.0);
    p.key(ENTER);
    p.seconds(1.0);
    let first = p.g().spot(Thing::Safe).unwrap();
    // A little to the right, or the player would hide it: the camera stays as it is.
    let ahead = [me[0] - 2.2 * 0.25f32.sin(), me[1] - 2.2 * 0.25f32.cos()];
    assert!((first.x - ahead[0]).abs() < 0.05 && (first.y - ahead[1]).abs() < 0.05, "{first:?} from {me:?}");
    assert_eq!(p.game.gazes, [], "there was no need to turn the camera");
    // Up, with the camera to the south and then to the east: turned before the piece is in the hand, and after.
    for (camera, turned, x, y) in [(PI, PI, 0.0, -0.1), (-FRAC_PI_2, -FRAC_PI_2, 0.1, 0.0), (PI, -FRAC_PI_2, 0.1, 0.0)] {
        p.game.gaze = Some(camera);
        let before = p.g().spot(Thing::Safe).unwrap();
        p.pick_up(Act::Put(Thing::Safe));
        p.seconds(3.0);
        p.game.gaze = Some(turned);
        p.key(TOP);
        p.seconds(1.0);
        p.key(ENTER);
        p.seconds(1.0);
        let s = p.g().spot(Thing::Safe).unwrap();
        assert!((s.x - before.x - x).abs() < 0.03 && (s.y - before.y - y).abs() < 0.03, "camera {camera}, then {turned}: from {before:?} to {s:?}");
    }
    p.correct();
}

/// Seen in the game: a piece began behind the camera, and the player had to look for it.
#[test]
fn the_camera_goes_to_a_piece_out_of_sight_and_then_it_is_the_players() {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    let place = for_sale();
    let mut p = Session::working(place);
    let me = near(place, 6.0, 0.0);
    p.go(me, 0);
    let off = |p: &Session, s: Spot| ((me[0] - s.x).atan2(s.y - me[1]) - p.game.gaze.unwrap() + PI).rem_euclid(TAU) - PI;
    // A tall shelf behind the player, on one side, would be between the camera and the piece: it goes to the other side.
    (p.game.heading, p.game.gaze) = (0.0, Some(0.0));
    let behind = |x: [f32; 2]| ([me[0] + x[0], me[1] - 2.0, me[2] - 1.0], [me[0] + x[1], me[1] - 0.6, me[2] + 1.6], 16);
    for (x, side) in [([0.25, 1.4], 0.35), ([-1.4, -0.25], -0.25)] {
        p.game.gaze = Some(0.0);
        p.game.boxes = vec![behind(x)];
        let spot = Spot { x: me[0], y: me[1] + 3.0, z: me[2] - 1.0, heading: 0.0 };
        p.g_mut().put(Thing::Safe, Some(spot));
        p.pick_up(Act::Put(Thing::Safe));
        p.seconds(2.0);
        assert!((off(&p, spot) - side).abs() < 0.01, "with a shelf at {x:?}, the piece is {} from the middle", off(&p, spot));
        p.key(BACK);
        p.seconds(1.0);
    }
    p.game.boxes.clear();
    // Behind the camera, to a side, with the player in front of it, and in sight.
    for (heading, gaze, turns) in [(2.0, PI, true), (-3.0, FRAC_PI_2, true), (0.5, -FRAC_PI_2, true), (1.0, 0.0, true), (1.0, 0.3, false), (0.0, -0.35, false)] {
        (p.game.heading, p.game.gaze, p.game.tilt) = (heading, Some(gaze), 0.4);
        p.game.gazes.clear();
        let spot = Spot { x: me[0], y: me[1] + 3.0, z: me[2] - 1.0, heading: 0.0 };
        p.g_mut().put(Thing::Safe, Some(spot));
        p.pick_up(Act::Put(Thing::Safe));
        p.seconds(2.0);
        assert!(p.m.is_placing());
        let (steps, now) = (p.game.gazes.clone(), off(&p, spot));
        assert_eq!(!steps.is_empty(), turns, "from {gaze}");
        if turns {
            assert!((now + 0.25).abs() < 0.01 && (p.game.tilt + 0.15).abs() < 0.01, "from {gaze} it stops {now} from the piece");
            let mut before = gaze;
            for s in &steps {
                let step = (s - before + PI).rem_euclid(TAU) - PI;
                assert!(step.abs() < 0.5, "from {gaze}, {step} in one frame: {steps:?}");
                before = *s;
            }
            assert!(steps.len() > 5, "{steps:?}");
        }
        // Up is away from who looks, and the camera is the player's again.
        p.game.gaze = Some(0.1);
        p.key(TOP);
        p.seconds(1.0);
        assert_eq!((p.game.gaze, p.game.gazes.len()), (Some(0.1), steps.len()));
        p.key(ENTER);
        p.seconds(1.0);
        let s = p.g().spot(Thing::Safe).unwrap();
        assert!((s.x - spot.x).abs() < 0.02 && (s.y - spot.y - 0.1).abs() < 0.02, "from {gaze}: {s:?}");
    }
    p.correct();
}

/// Seen in the game: with the key held, a locker went through the wall and was gone.
#[test]
fn a_wall_stops_the_piece_that_is_in_the_hand() {
    let place = for_sale();
    let mut p = Session::working(place);
    let me = near(place, 6.0, 0.0);
    p.go(me, 0);
    p.game.gaze = Some(0.2);
    let [_, right, back, _] = Thing::Safe.size();
    // A wall to the north with a bump in it, and one to the east.
    let at = |x: f32, y: f32| [me[0] + x, me[1] + y];
    p.game.faces = vec![[at(-9.0, 3.0), at(1.0, 3.0)], [at(1.0, 3.0), at(1.0, 2.95)], [at(1.0, 2.95), at(1.3, 2.95)], [at(1.3, 2.95), at(1.3, 3.0)], [at(1.3, 3.0), at(3.0, 3.0)], [at(3.0, 3.0), at(3.0, -9.0)]];
    let floor = me[2] - 1.0;
    p.g_mut().put(Thing::Safe, Some(Spot { x: me[0], y: me[1] + 1.5, z: floor, heading: 0.0 }));
    let go = |p: &mut Session, thing: Thing, keys: &[u8]| {
        p.pick_up(Act::Put(thing));
        p.seconds(2.0);
        p.game.gaze = Some(0.2);
        for t in keys {
            (0..18).for_each(|_| p.key(*t));
        }
        p.seconds(0.5);
        p.key(ENTER);
        p.seconds(1.0);
        p.g().spot(thing).unwrap()
    };
    let s = go(&mut p, Thing::Safe, &[TOP]);
    assert!((me[1] + 3.0 - s.y - back - 0.02).abs() < 0.01, "{s:?} from {me:?}");
    // Along the wall and over the bump, up to the other wall.
    let s = go(&mut p, Thing::Safe, &[RIGHT]);
    assert!((me[0] + 3.0 - s.x - right - 0.02).abs() < 0.01 && me[1] + 3.0 - s.y - back < 0.08, "{s:?} from {me:?}");
    // Both ways at once, the free one goes on; and it comes back.
    let s = go(&mut p, Thing::Safe, &[TOP, LEFT]);
    assert!(s.x < me[0] + 1.5 && s.y < me[1] + 3.0 - back, "{s:?} from {me:?}");
    let s = go(&mut p, Thing::Safe, &[BOTTOM]);
    assert!(s.y < me[1] + 1.5, "{s:?} from {me:?}");
    // With a side to the wall, it is the side that stops.
    p.g_mut().put(Thing::Shelf(0), Some(Spot { x: me[0], y: me[1] + 1.5, z: floor, heading: -std::f32::consts::FRAC_PI_2 }));
    let s = go(&mut p, Thing::Shelf(0), &[TOP]);
    assert!((me[1] + 3.0 - s.y - Thing::Shelf(0).size()[0] - 0.02).abs() < 0.01, "{s:?} from {me:?}");
    // One that is on the other side comes to the player.
    p.g_mut().put(Thing::Safe, Some(Spot { x: me[0], y: me[1] + 4.0, z: floor, heading: 0.0 }));
    let s = go(&mut p, Thing::Safe, &[BOTTOM]);
    assert!(s.y < me[1] + 2.0, "{s:?} from {me:?}");
    p.correct();
}

/// Seen in the game: in a yard with walls full of things, the row left a shelf standing in the middle of the way.
#[test]
fn a_row_does_not_stand_in_the_open_where_there_are_walls() {
    let place = for_sale();
    let mut p = Session::at(place);
    let me = near(place, 0.0, 0.0);
    p.go(me, 0);
    // The only wall has room for one shelf, and there is a lot of open ground.
    p.game.faces = vec![[[me[0] - 1.1, me[1] + 5.0], [me[0] + 1.1, me[1] + 5.0]]];
    p.game.heading = 0.0;
    [Thing::Keys, Thing::Safe, Thing::Guns, Thing::Gear].iter().for_each(|t| p.g_mut().put(*t, Some(Spot { x: me[0] + 60.0, y: me[1], z: me[2] - 1.0, heading: 0.0 })));
    (p.g_mut().shelves, p.g_mut().benches) = (4, 2);
    p.pick_up(Act::PutAll);
    p.seconds(3.0);
    assert!(p.m.is_placing());
    p.game.lines = [0; 2];
    p.key(ENTER);
    p.seconds(0.2);
    let looks = p.game.lines[1];
    let row: Vec<(Thing, Spot)> = p.g().placed().filter(|(_, s)| (s.x - me[0]).abs() < 30.0).collect();
    assert!(row.len() == 1 && (row[0].1.y - me[1] - 5.0).abs() < 0.05, "{row:?}");
    assert!(!p.m.is_placing() && p.game.subtitles.last().unwrap().contains("No more room here"), "{:?}", p.game.subtitles);
    assert!(looks < 120, "{looks} looks at once");
    p.correct();
}

#[test]
fn a_medkit_is_for_the_player_too() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.g_mut().put(Thing::Gear, Some(Spot { x: PLACES[place].pos[0] - 2.0, y: PLACES[place].pos[1] + 4.0, z: PLACES[place].pos[2] - 1.0, heading: 0.0 }));
    (p.g_mut().stock.vests, p.g_mut().stock.medkits) = (2, 2);
    p.go(near(place, -2.0, 2.6), 0);
    p.game.player_health = 80;
    p.press_prompt("VEST LOCKER");
    assert_eq!(p.m.screen(), Some(Screen::Piece(Thing::Gear)));
    p.choose(|a| *a == Act::Bandage);
    assert_eq!((p.game.player_health, p.g().stock.medkits, p.m.message()), (200, 1, Some("You are well again")));
    // What there is no need for goes back.
    p.choose(|a| *a == Act::Bandage);
    assert_eq!((p.g().stock.medkits, p.m.message()), (1, Some("You are not hurt")));
    p.correct();
}

/// Seen in the game: a piece of furniture went to the other side of the street, and a fight began from next door.
#[test]
fn what_is_done_at_a_place_is_only_done_inside_it() {
    let place = for_sale();
    let mut p = Session::working(place);
    let a = of_place(place as u8);
    let out = |m: f32| [a.center[0] + a.radius + m, a.center[1], PLACES[place].pos[2]];
    p.go(out(3.0), 0);
    let before = (p.g().things, p.g().gate);
    // The row says why, and nothing happens.
    for act in [Act::PutAll, Act::Put(Thing::Shelf(0)), Act::Put(Thing::Bench(0))] {
        p.pick_up(act);
        p.seconds(1.0);
        assert!(!p.m.is_placing() && p.m.message().is_some_and(|m| m.contains("territory")), "{:?}", p.m.message());
        p.put_phone_away();
    }
    assert_eq!((p.g().things, p.g().gate), before);
    // From inside, it stops at the edge.
    p.go(out(-1.5), 0);
    p.pick_up(Act::Put(Thing::Shelf(0)));
    p.seconds(2.0);
    assert!(p.m.is_placing());
    for (key, times) in [(TOP, 40), (BOTTOM, 40), (RIGHT, 80)] {
        (0..times).for_each(|_| p.key(key));
    }
    p.key(ENTER);
    p.seconds(1.0);
    assert!(!p.m.is_placing(), "what is at the edge can be placed");
    let s = p.g().spot(Thing::Shelf(0)).unwrap();
    assert!((-0.2..=0.0).contains(&a.edge([s.x, s.y, s.z])), "{s:?} {a:?}");
    p.correct();
    // The place of another gang: from outside there is no attack.
    let theirs = of_a_gang();
    let a = of_place(theirs as u8);
    let mut p = Session::working(place);
    p.member(Job::Guard, Some(4));
    p.g_mut().follow(0, true);
    for (away, begins) in [(8.0, false), (-3.0, true)] {
        let mut at = [a.center[0] + a.radius + 20.0, a.center[1], PLACES[theirs].pos[2]];
        while a.edge(at) > away {
            at[0] -= 0.1;
        }
        p.go(at, 0);
        p.gather();
        p.open_on_phone();
        p.choose(|a| *a == Act::Full(Screen::Places));
        p.seconds(1.5);
        p.choose(|a| *a == Act::Go(Screen::Place(theirs as u8)));
        p.choose(|a| *a == Act::Attack(theirs as u8));
        assert_eq!(p.m.war().is_some(), begins, "{away} m: {:?}", p.m.message());
        assert!(begins || p.m.message().is_some_and(|m| m.contains("Go inside their territory")), "{:?}", p.m.message());
        (0..3).for_each(|_| if p.m.screen().is_some() { p.key(BACK) });
    }
    // Leaving it in the middle: the game says to go back, and then it is lost.
    p.go([a.center[0] + a.radius + 60.0, a.center[1], PLACES[theirs].pos[2]], 0);
    assert!(p.game.objectives.iter().any(|o| o.1.starts_with("Go back to")), "{:?}", p.game.objectives);
    p.seconds(30.0);
    assert!(p.m.war().is_none() && p.g().owners[theirs] == 0);
    p.correct();
}

/// What was already outside, from before there was a limit, waits for another place.
#[test]
fn a_piece_left_outside_the_ground_has_to_be_placed_again() {
    let place = for_sale();
    let mut p = Session::working(place);
    let c = of_place(place as u8).center;
    p.g_mut().put(Thing::Shelf(0), Some(Spot { x: c[0] + 84.0, y: c[1], z: c[2], heading: 0.0 }));
    p.seconds(6.0);
    p.load();
    p.seconds(3.0);
    assert_eq!((p.g().unplaced().filter(|t| *t == Thing::Shelf(0)).count(), p.g().placed().count(), p.g().founded), (1, 2, true));
    assert_eq!(p.log_text("outside the ground of the headquarters"), 1);
    assert!(p.m.menu().chat.iter().any(|l| l.text.contains("Choose their place again")), "{:?}", p.m.menu().chat.len());
    p.correct();
}

#[test]
fn who_goes_with_the_player_gets_in_the_vehicle_and_out_of_it() {
    let mut p = Session::at(for_sale());
    let keys = [p.member(Job::Guard, None), p.member(Job::Idle, None)];
    (0..2).for_each(|i| assert!(p.g_mut().follow(i, true)));
    p.go(STREET, 0);
    p.gather();
    p.game.roads = vec![(STREET, 500.0)];
    let car = p.drive();
    p.seconds(12.0);
    let seats = |p: &Session| keys.map(|k| p.body(k).and_then(|x| x.seat));
    let mut taken = seats(&p);
    taken.sort();
    assert_eq!(taken, [Some((car, 0)), Some((car, 1))], "{:#?}", p.game.log_text);
    assert!(p.game.dots.is_empty(), "no buttons while driving: {:?}", p.game.dots);
    p.walk([600.0, 0.0, 30.0], 25.0);
    assert!(seats(&p).iter().all(Option::is_some));
    p.get_out();
    p.seconds(3.0);
    assert_eq!(seats(&p), [None; 2]);
    p.walk([660.0, 0.0, 30.0], 4.0);
    p.gather();
    assert_eq!(p.standing(), 2);
    p.correct();
}

#[test]
fn nobody_shows_up_out_of_nowhere_next_to_the_player() {
    let mut p = Session::at(for_sale());
    let key = p.member(Job::Guard, None);
    p.g_mut().follow(0, true);
    p.go(STREET, 0);
    // The first time they are seen, wherever they come from.
    let born = |p: &mut Session| {
        for _ in 0..600 {
            if let Some(x) = p.body(key) {
                return (distance(x.pos, p.game.player.unwrap()), p.game.in_view(x.pos));
            }
            p.frames(1);
        }
        panic!("nobody came: {:#?}", p.game.log_text);
    };
    let (away, in_view) = born(&mut p);
    assert!(away > 45.0 && !in_view, "{away}");
    p.gather();
    // The player leaves without waiting: they stay behind, leave the game out of sight and only come back on foot.
    p.drive();
    p.walk([900.0, 0.0, 30.0], 30.0);
    p.seconds(5.0);
    assert_eq!((p.standing(), p.g().followers()), (0, 1), "{:#?}", p.game.log_text);
    p.get_out();
    let (away, in_view) = born(&mut p);
    assert!(away > 45.0 && !in_view, "{away}");
    p.gather();
    // On foot, far away at once: they start again from out of sight, and nobody is moved in front of the player.
    p.go([1500.0, 0.0, 30.0], 0);
    p.gather();
    assert_eq!(p.standing(), 1);
    p.correct();
}

const GREETS: u32 = 0x9123_729A;
const THANKS: u32 = 0x697B_520F;
const ON_GUARD: u32 = 0x5EC6_6872;

#[test]
fn the_crew_speaks_of_what_happens_to_it() {
    let mut p = Session::working(for_sale());
    let key = p.member(Job::Guard, None);
    p.g_mut().follow(0, true);
    p.go(STREET, 0);
    p.gather();
    p.seconds(4.0);
    let lines = |p: &Session| p.body(key).unwrap().said.iter().map(|s| s.1).collect::<Vec<_>>();
    assert_eq!(lines(&p), [GREETS], "once, when they get close");
    p.seconds(6.0);
    p.g_mut().crew[0].weapon = Some(4);
    p.seconds(1.5);
    assert_eq!(lines(&p), [GREETS, THANKS]);
    let thug = p.game.add_person(1234, [8.0, 0.0, 30.0], 0.0, false);
    p.seconds(10.0);
    (p.game.aimed, p.game.player_shoots) = (Some(thug), true);
    p.seconds(3.0);
    assert_eq!(lines(&p).last(), Some(&0xCBC1_7D77), "{:#?}", p.game.log_text);
    p.seconds(20.0);
    assert!(lines(&p).contains(&0xCB5E_DD9E), "and they provoke who they fight: {:X?}", lines(&p));
    p.correct();
}

/// The game refuses a line now and then. One refusal is not a voice without it; two are, and nobody asks for it again.
#[test]
fn a_line_refused_once_is_said_the_next_time() {
    for refusals in [1, 2] {
        let mut p = Session::working(for_sale());
        let key = p.member(Job::Guard, None);
        p.g_mut().follow(0, true);
        p.go(STREET, 0);
        p.gather();
        p.seconds(10.0);
        for gun in 0..=refusals {
            p.game.mute = if gun < refusals { vec![THANKS] } else { vec![] };
            p.g_mut().crew[0].weapon = Some(gun);
            // Out of sight they would come back with the new gun only.
            for _ in 0..60 {
                let id = p.body(key).unwrap().id;
                p.look_at(id);
                p.seconds(0.5);
            }
        }
        let thanked = p.body(key).unwrap().said.iter().filter(|s| s.1 == THANKS).count();
        assert_eq!(thanked, (refusals == 1) as usize, "{refusals}: {:X?}", p.body(key).unwrap().said);
        p.correct();
    }
}

#[test]
fn nobody_talks_over_the_others_or_all_the_time() {
    let mut p = Session::working(for_sale());
    // One of the greetings is in no voice: the next one is said, and the first is not asked for forever.
    p.game.mute = vec![GREETS];
    let keys: Vec<u16> = (0..3).map(|_| p.member(Job::Guard, None)).collect();
    (0..3).for_each(|i| assert!(p.g_mut().follow(i, true)));
    p.go(STREET, 0);
    p.gather();
    p.seconds(150.0);
    let mut all: Vec<(i32, u32)> = keys.iter().flat_map(|k| p.body(*k).unwrap().said.clone()).collect();
    all.sort();
    let (answers, all): (Vec<(i32, u32)>, Vec<(i32, u32)>) = all.into_iter().partition(|s| s.1 >> 16 == 0x75DC);
    let (hello, guard): (Vec<&(i32, u32)>, Vec<&(i32, u32)>) = all.iter().partition(|s| s.1 >> 16 == 0x9C02);
    assert!(hello.len() == 3 && hello.iter().all(|s| s.1 == 0x9C02_3ECA), "{all:X?}");
    assert!(guard.iter().all(|s| s.1 == ON_GUARD || s.1 >> 16 == 0x9DB3), "{all:X?}");
    // Who is next to someone talks to them, and the answer comes when the first line is over.
    let asked: Vec<i32> = guard.iter().filter(|s| s.1 != ON_GUARD).map(|s| s.0).collect();
    assert!(!asked.is_empty() && asked.len() == answers.len(), "{all:X?} {answers:X?}");
    assert!(asked.iter().zip(&answers).all(|(a, b)| (55..=90).contains(&(b.0 - a))), "{all:X?} {answers:X?}");
    assert!((2..=8).contains(&guard.len()), "the silence is broken now and then: {all:X?}");
    assert!(all.windows(2).all(|w| w[1].0 - w[0].0 > 72), "one at a time: {all:X?}");
    assert!(guard.windows(2).all(|w| w[1].0 - w[0].0 > 590), "{all:X?}");
    p.correct();
}

/// The one who asked leaves the game before the answer: nobody listens to who is not there.
#[test]
fn nobody_answers_who_is_gone() {
    let mut p = Session::working(for_sale());
    let keys: Vec<u16> = (0..3).map(|_| p.member(Job::Guard, None)).collect();
    (0..3).for_each(|i| assert!(p.g_mut().follow(i, true)));
    p.go(STREET, 0);
    p.gather();
    let asked = |p: &Session| p.game.people.iter().find(|x| x.said.last().is_some_and(|s| s.1 >> 16 == 0x9DB3)).map(|x| x.id);
    let mut turns = 0;
    while asked(&p).is_none() {
        p.frames(3);
        turns += 1;
        assert!(turns < 1500, "{keys:?} {:#?}", p.game.log_text);
    }
    let gone = asked(&p).unwrap();
    p.game.take_away(gone);
    p.seconds(3.0);
    p.correct();
}

/// Seen in the game: on a roof, two of the crew showed up on the next one and fell on the street in between.
#[test]
fn nobody_comes_from_a_roof_with_a_street_in_between() {
    let mut p = Session::at(for_sale());
    let key = p.member(Job::Guard, None);
    p.g_mut().follow(0, true);
    p.game.solids = vec![(-1e6, 1e6, -300.0)];
    p.go(STREET, 0);
    p.seconds(20.0);
    assert!(p.body(key).is_none(), "{:#?}", p.game.log_text);
    assert_eq!(p.log_text("on the other side of a gap"), 1);
    // The player goes down: they come.
    p.game.solids.clear();
    p.seconds(15.0);
    assert!(p.body(key).is_some(), "{:#?}", p.game.log_text);
    p.correct();
}

#[test]
fn if_the_group_does_not_work_they_come_by_themselves() {
    for no_group in [false, true] {
        let mut p = Session::at(for_sale());
        let key = p.member(Job::Guard, None);
        p.g_mut().follow(0, true);
        // One time nobody finds the way around either: they come straight.
        (p.game.no_group, p.game.group_walks, p.game.no_way) = (no_group, no_group, no_group);
        p.go(STREET, 0);
        p.gather();
        p.walk([80.0, 0.0, 30.0], 3.0);
        p.seconds(25.0);
        assert!(distance(p.body(key).unwrap().pos, p.game.player.unwrap()) < 13.0, "{:#?}", p.game.log_text);
        p.correct();
    }
}

fn save_keys(saved_keys: &[(u32, u32, u8)]) {
    let (table, groups, actions, excess) = (BASE + 0x0AB7_7B90, 0x3_0000_0000u64, 0x4_0000_0000u64, 0x5_0000_0000u64);
    let how_many = 4u32;
    let mut t = vec![0u8; 0x50];
    t[0x30..0x34].copy_from_slice(&how_many.to_le_bytes());
    t[0x38..0x40].copy_from_slice(&groups.to_le_bytes());
    t[0x48..0x50].copy_from_slice(&actions.to_le_bytes());
    let mut g = vec![0u8; 0x90 * how_many as usize];
    (0..how_many as usize).for_each(|i| g[0x90 * i..][..16].fill(0x80));
    let mut a = vec![0u8; 0x160 * saved_keys.len()];
    let mut s = vec![0u8; 0x100 * saved_keys.len()];
    for (n, (action, key, on)) in saved_keys.iter().enumerate() {
        let base = 0x90 * (action / 128 % how_many) as usize;
        let i = (0..16).find(|i| g[base + i] == 0x80).unwrap();
        g[base + i] = (action % 128) as u8;
        g[base + 0x10 + 8 * i..][..4].copy_from_slice(&action.to_le_bytes());
        g[base + 0x14 + 8 * i..][..2].copy_from_slice(&(n as u16).to_le_bytes());
        let o = excess + 0x100 * n as u64;
        a[0x160 * n + 4..][..4].copy_from_slice(&1u32.to_le_bytes());
        a[0x160 * n + 8..][..8].copy_from_slice(&o.to_le_bytes());
        let d = &mut s[0x100 * n..][..0x100];
        d[0..8].copy_from_slice(&(o + 0x10).to_le_bytes()); // the list of uses
        d[0x20..0x28].copy_from_slice(&(o + 0x80).to_le_bytes()); // the set of this use
        d[0x51] = *on;
        d[0x84..0x88].copy_from_slice(&1u32.to_le_bytes());
        d[0x88..0x90].copy_from_slice(&(o + 0xA0).to_le_bytes());
        d[0xA0..0xA4].copy_from_slice(&key.to_le_bytes());
    }
    MEMORY.with_borrow_mut(|m| {
        m.insert(BASE + 0x0677_FB61, b"OceanWaveSim".to_vec());
        m.extend([(table, t), (groups, g), (actions, a), (excess, s)]);
    });
}
/// The other thread runs on the PC's clock, not on the fake game's.
fn until_apart(p: &mut Session, what: &str, is_it: impl Fn(&Session) -> bool) {
    for _ in 0..600 {
        p.frames(1);
        if is_it(p) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("{what}: {:#?}", p.game.log_text);
}

/// Reading the memory of the game for the keys took 54 ms of a frame, and asking for a pad that does not exist up to 9.
#[test]
fn no_frame_waits_for_the_saved_keys_or_for_a_missing_pad() {
    let _alone = ONE_APART.lock().unwrap_or_else(|e| e.into_inner());
    (PAD_APART.store(false, SeqCst), WAIT_APART.store(false, SeqCst));
    let mut p = Session::new();
    save_keys(&[(0x3085_88E6, 0xA2, 1), (0x43DB_F61F, 0x45, 1)]);
    // Only the other thread finds them.
    *APART.lock().unwrap() = Some(MEMORY.with_borrow_mut(std::mem::take));
    assert!(p.m.work_apart());
    p.go(STREET, 0);
    until_apart(&mut p, "the keys did not arrive", |p| p.log_text("player's keys: accept=45 back=A2") == 1);
    // While the other thread waits, the game goes on: the phone opens, the app opens and closes, the phone goes away.
    WAIT_APART.store(true, SeqCst);
    p.seconds(31.0);
    p.open_on_phone();
    p.seconds(3.0);
    p.put_phone_away();
    p.seconds(4.0);
    WAIT_APART.store(false, SeqCst);
    p.open_on_phone();
    p.seconds(3.0);
    assert!(p.game.no_pad.is_empty(), "{:?}", p.game.no_pad);
    assert_eq!(p.log_text("could not read the player's keys"), 0);
    p.put_phone_away();
    p.correct();
}

/// It happened in the game after a fight: no group, and a new one that does not take the player as its leader.
#[test]
fn without_a_group_at_all_they_do_not_keep_trying_it() {
    let mut p = Session::at(for_sale());
    let key = p.member(Job::Guard, None);
    p.g_mut().follow(0, true);
    (p.game.no_group, p.game.no_leader, p.game.group_walks) = (true, true, false);
    p.go(STREET, 0);
    p.seconds(20.0);
    for step in 0..4 {
        p.walk([30.0, 0.0, 30.0], 3.0);
        p.seconds(6.0);
        let away = distance(p.body(key).unwrap().pos, p.game.player.unwrap());
        assert!(away < 13.0, "{step}: {away} m, {:#?}", p.game.log_text);
    }
    assert!(p.log_text("goes in the group") <= 1, "{:#?}", p.game.log_text);
    p.correct();
}

#[test]
fn the_stash_shows_the_pictures_of_the_game_and_gives_them_back() {
    let mut p = Session::working(for_sale());
    let g = p.g_mut();
    (g.stock.guns, g.stock.goods, g.stock.material) = ([2; 12], [15, 5, 5], 40);
    p.open_on_phone();
    p.page(Screen::Stash);
    p.paint();
    p.seconds(1.0);
    let first: Vec<u64> = p.game.drawn_before.iter().map(|d| d.0).collect();
    assert!(!first.is_empty(), "{:#?}", p.game.log_text);
    // The cards go by, and with them the pictures.
    (0..12).for_each(|_| p.key(BOTTOM));
    p.paint();
    p.seconds(3.0);
    let last: Vec<u64> = p.game.drawn_before.iter().map(|d| d.0).collect();
    assert!(!last.is_empty() && last != first);
    assert!(p.game.pictures.len() <= 16, "{}", p.game.pictures.len());
    p.put_phone_away();
    p.seconds(3.0);
    assert!(p.game.pictures.is_empty());
    p.correct();
    // Without room for them, the screens open all the same.
    p.game.other_pictures = 32;
    p.open_on_phone();
    p.page(Screen::Stash);
    p.paint();
    p.seconds(1.0);
    assert!(p.game.on_glass() == 2 && p.game.drawn_before.is_empty() && p.game.errors.is_empty(), "{:#?}", p.game.errors);
}

#[test]
fn the_games_guards_take_the_side_of_a_partner_only_at_its_places() {
    let theirs = of_a_gang();
    let mut p = Session::at(for_sale());
    p.go(near(theirs, 5.0, 0.0), 0);
    let guard = |p: &mut Session, dx: f32, dy: f32, task: Task| {
        let h = p.game.add_person(FACTIONS[0].models[0], near(theirs, dx, dy), 0.0, false);
        p.game.people.iter_mut().filter(|x| x.id == h).for_each(|x| (x.side, x.task) = (GUARD_SIDE, task));
        h
    };
    // One goes on with what they were doing; the other is already in a fight with the player.
    let quiet = guard(&mut p, 10.0, 0.0, Task::Gesture(7));
    let passer_by = p.game.add_person(1234, near(theirs, 5.0, 3.0), 0.0, false);
    p.seconds(2.0);
    let side = |p: &Session, h: u64| p.game.people.iter().find(|x| x.id == h).map(|x| (x.side == PLAYER_SIDE, x.calm)).unwrap();
    assert_eq!(side(&p, quiet), (false, false));
    p.g_mut().partners[0] = true;
    let angry = guard(&mut p, 0.0, 12.0, Task::Fight(PLAYER));
    p.seconds(2.0);
    let task = |p: &Session, h: u64| p.game.people.iter().find(|x| x.id == h).unwrap().task;
    assert_eq!((task(&p, angry), task(&p, quiet)), (Task::Still, Task::Gesture(7)));
    assert_eq!((side(&p, quiet), side(&p, angry), side(&p, passer_by)), ((true, true), (true, true), (false, false)));
    // The partnership is over: they are as the game had them, long after the change.
    p.seconds(15.0);
    p.g_mut().partners[0] = false;
    p.seconds(2.0);
    let of_the_game = |p: &Session, h: u64| p.game.people.iter().find(|x| x.id == h).map(|x| (x.side, x.calm)).unwrap();
    assert_eq!(of_the_game(&p, quiet), (GUARD_SIDE, false), "{:#?}", p.game.log_text);
    p.correct();
}

/// At a place of the gang nobody of the game stays: out of sight they are gone, and whoever the player sees walks out first.
#[test]
fn a_place_of_the_gang_is_emptied_of_the_people_of_the_game() {
    let ours = for_sale();
    let mut p = Session::at(ours);
    let c = of_place(ours as u8).center;
    let at = |dx: f32, dy: f32| [c[0] + dx, c[1] + dy, c[2] + 1.0];
    let me = p.game.player.unwrap();
    let ahead = |far: f32| { let (s, k) = p.game.heading.sin_cos(); [me[0] - s * far, me[1] + k * far, c[2] + 1.0] };
    let (seen, unseen) = (ahead(6.0), ahead(-6.0));
    assert!(of_place(ours as u8).holds(seen) && of_place(ours as u8).holds(unseen));
    let mut add = |pos: V3, side: u32, task: Task| {
        let h = p.game.add_person(1234, pos, 0.0, false);
        p.game.people.iter_mut().filter(|x| x.id == h).for_each(|x| (x.side, x.task) = (side, task));
        h
    };
    let before = add(seen, GUARD_SIDE, Task::Fight(PLAYER));
    let behind = add(unseen, GUARD_SIDE, Task::Still);
    let police = add(at(0.5, 0.5), POLICE, Task::Still);
    let upstairs = add([c[0], c[1], c[2] + 40.0], 1, Task::Still);
    let far = add([c[0] + of_place(ours as u8).radius + 3.0, c[1], c[2] + 1.0], GUARD_SIDE, Task::Still);
    let is_here = |p: &Session, h: u64| p.game.people.iter().any(|x| x.id == h);
    p.seconds(1.0);
    assert!(is_here(&p, before) && !is_here(&p, behind), "{:#?}", p.game.log_text);
    let x = p.game.people.iter().find(|x| x.id == before).unwrap();
    assert!(x.side == PLAYER_SIDE && x.calm && matches!(x.task, Task::Walk(..)), "{x:?}");
    p.seconds(16.0);
    assert!(!is_here(&p, before) && [police, upstairs, far].into_iter().all(|h| is_here(&p, h)), "{:#?}", p.game.log_text);
    assert!(p.game.log_text.iter().any(|r| r.contains("is of the gang: ")), "{:#?}", p.game.log_text);
    p.correct();
}

/// The furniture, the goods and the sets of things go too, once the interior is there and every time it comes back. They
/// are the game's again when the place is lost, and during a mission.
#[test]
fn the_things_of_the_game_leave_a_place_of_the_gang_and_come_back_with_the_game() {
    const LAB: usize = 34;
    let clutter = CLUTTER.iter().find(|c| c.place == LAB as u8).unwrap();
    let door = 0x4589_E926_8CD1_492B;
    let mut p = Session::new();
    p.seconds(1.0);
    let c = of_place(LAB as u8).center;
    p.game.home = Some((c, 25.0, 700));
    p.game.belongings = clutter.pieces.iter().map(|x| (x.0, x.1)).chain([(door, [1799.75, 605.74, 2.14])]).enumerate()
        .map(|(i, (model, pos))| Belonging { id: BELONGINGS + i as u64, model, pos, gone: false }).collect();
    p.game.sets = clutter.sets.iter().enumerate().map(|(i, s)| (*s, i < 3)).collect();
    p.settle_at(LAB);
    p.seconds(6.0);
    let gone = |p: &Session| p.game.belongings.iter().filter(|b| b.gone).count();
    let on = |p: &Session| clutter.sets.iter().map(|s| p.game.sets[s]).collect::<Vec<_>>();
    let all = clutter.pieces.len();
    assert!(all > 300 && !p.game.belongings[all].gone, "the doors stay");
    assert_eq!((gone(&p), on(&p)), (all, vec![false; 4]), "{:#?}", p.game.log_text);
    // The game loads the interior again, with everything in it.
    p.game.home = Some((c, 25.0, 701));
    p.game.belongings.iter_mut().for_each(|b| b.gone = false);
    p.seconds(6.0);
    assert_eq!(gone(&p), all);
    // One of them shows up again on its own, next to the player.
    let at = p.game.belongings[7].pos;
    p.go(at, 0);
    p.game.belongings[7].gone = false;
    p.seconds(6.0);
    assert_eq!(gone(&p), all, "{:#?}", p.game.log_text);
    // A mission has the place as the game made it, and the gang has it back after.
    p.game.mission = true;
    p.seconds(6.0);
    assert_eq!((gone(&p), on(&p)), (0, vec![true, true, true, false]));
    p.game.mission = false;
    p.seconds(6.0);
    assert_eq!((gone(&p), on(&p)), (all, vec![false; 4]));
    // Somebody takes the place.
    let g = p.g_mut();
    (g.owners[LAB], g.hq) = (0, None);
    p.seconds(6.0);
    assert_eq!((gone(&p), on(&p)), (0, vec![true, true, true, false]));
    // The gang takes it back, and has second thoughts while its things are still going back.
    p.g_mut().owners[LAB] = OURS;
    p.seconds(6.0);
    assert_eq!(gone(&p), all);
    p.g_mut().owners[LAB] = 0;
    while gone(&p) == all {
        p.frames(1);
    }
    assert!(gone(&p) > all / 2, "a little at a time: {}", gone(&p));
    p.g_mut().owners[LAB] = OURS;
    p.seconds(6.0);
    assert_eq!((gone(&p), on(&p)), (all, vec![false; 4]));
    // Nothing is left behind when the mod goes away in the middle of it.
    p.g_mut().owners[LAB] = 0;
    while gone(&p) == all {
        p.frames(1);
    }
    p.m.shut_down(true);
    assert_eq!((gone(&p), on(&p)), (0, vec![true, true, true, false]));
    p.correct();
}

/// Who regrets it abandons the headquarters on the phone, and the place is again as the game had it: with its things, its
/// sets and its people, and without anything of the gang.
#[test]
fn an_abandoned_headquarters_is_again_as_the_game_had_it() {
    const LAB: usize = 34;
    let clutter = CLUTTER.iter().find(|c| c.place == LAB as u8).unwrap();
    let c = of_place(LAB as u8).center;
    let gone = |p: &Session| p.game.belongings.iter().filter(|b| b.gone).count();
    let on = |p: &Session| clutter.sets.iter().filter(|s| p.game.sets[s]).count();
    for is_away in [false, true] {
        let mut p = Session::new();
        p.seconds(1.0);
        p.game.home = Some((c, 25.0, 700));
        p.game.belongings = clutter.pieces.iter().enumerate().map(|(i, x)| Belonging { id: BELONGINGS + i as u64, model: x.0, pos: x.1, gone: false }).collect();
        p.game.sets = clutter.sets.iter().enumerate().map(|(i, s)| (*s, i < 3)).collect();
        p.settle_at(LAB);
        p.g_mut().put(Thing::Safe, Some(Spot { x: c[0] + 1.0, y: c[1], z: c[2], heading: 0.0 }));
        p.seconds(6.0);
        assert_eq!((gone(&p), on(&p)), (clutter.pieces.len(), 0), "{:#?}", p.game.log_text);
        if is_away {
            // The game puts the interior away when the player is far.
            p.go([c[0] + 900.0, c[1], c[2]], 0);
            p.game.home = None;
            p.seconds(6.0);
        }
        p.open_on_phone();
        p.page(Screen::Base);
        p.choose(|a| *a == Act::Leave(LAB as u8));
        assert!(p.g().hq.is_some(), "one press is not enough");
        p.choose(|a| *a == Act::Leave(LAB as u8));
        assert_eq!((p.g().hq, p.g().owners[LAB], p.g().placed().count(), p.g().cash), (None, PLACES[LAB].owner, 0, 100_000));
        p.put_phone_away();
        p.seconds(6.0);
        assert_eq!(gone(&p), 0, "{:#?}", p.game.log_text);
        if is_away {
            assert_eq!(on(&p), 0, "nothing is asked of an interior that is not there");
            p.go(PLACES[LAB].pos, 0);
            p.game.home = Some((c, 25.0, 702));
            p.seconds(1.5);
        }
        assert_eq!(on(&p), 3, "{:#?}", p.game.log_text);
        // Nobody is sent away anymore.
        let guard = p.game.add_person(1234, [c[0] + 2.0, c[1], c[2] + 1.0], 0.0, false);
        p.game.people.iter_mut().filter(|x| x.id == guard).for_each(|x| x.side = GUARD_SIDE);
        p.seconds(20.0);
        let x = p.game.people.iter().find(|x| x.id == guard).expect("they live there again");
        assert_eq!((x.side, x.calm), (GUARD_SIDE, false));
        p.correct();
    }
}

/// The fallen can still be searched; and at a place of someone else nobody is touched.
#[test]
fn the_fallen_stay_while_the_player_is_close_and_other_places_are_left_alone() {
    let (ours, theirs) = (for_sale(), of_a_gang());
    let mut p = Session::at(ours);
    let c = of_place(ours as u8).center;
    let me = p.game.player.unwrap();
    let down = p.game.add_person(1234, [me[0] + 2.0, me[1], c[2] + 1.0], 0.0, false);
    let other = p.game.add_person(1234, near(theirs, 1.0, 0.0), 0.0, false);
    p.game.people.iter_mut().filter(|x| [down, other].contains(&x.id)).for_each(|x| x.side = GUARD_SIDE);
    p.game.people.iter_mut().filter(|x| x.id == down).for_each(|x| x.health = 0);
    let is_here = |p: &Session, h: u64| p.game.people.iter().any(|x| x.id == h);
    p.seconds(20.0);
    assert!(is_here(&p, down));
    p.go([me[0] + 70.0, me[1], me[2]], 0);
    p.seconds(2.0);
    assert!(!is_here(&p, down));
    p.go(near(theirs, 5.0, 0.0), 0);
    p.seconds(5.0);
    assert!(is_here(&p, other));
    p.correct();
}

/// As the partner of the story does: with cover, distance and ducking left as they come, and only then what is of the gang.
#[test]
fn the_crew_fights_the_way_the_partner_of_the_story_does() {
    let mut p = Session::working(for_sale());
    (0..2).for_each(|_| _ = p.member(Job::Guard, Some(4)));
    let (man, woman) = (LOOKS.iter().position(|l| !l.woman).unwrap(), LOOKS.iter().position(|l| l.woman).unwrap());
    (p.g_mut().crew[0].look, p.g_mut().crew[1].look) = (man as _, woman as _);
    let keys = [0, 1].map(|i| key_of(&p.g().crew[i]));
    assert!((0..2).all(|i| p.g_mut().follow(i, true)), "both of them go along");
    p.go(STREET, 0);
    p.gather();
    for (key, nature) in keys.into_iter().zip([0x2B16_1C68, 0xFF31_A8C6]) {
        let x = p.body(key).unwrap();
        assert_eq!(x.nature, nature, "each one takes after the partner of their own sex");
        assert!([15, 38, 48, 76, 96, 102].iter().all(|n| !x.ways.contains_key(n)), "cover, distance and ducking are left alone: {:?}", x.ways);
        assert!([7, 43, 50].iter().all(|n| x.ways.get(n) == Some(&true)) && x.ways.get(&8) == Some(&false), "they never run: {:?}", x.ways);
    }
    p.correct();
}

/// Behind cover the game has them look out every 10 s: an order in the meantime would have them start all over.
#[test]
fn who_is_behind_cover_is_not_told_to_fight_again() {
    let mut p = Session::working(for_sale());
    let key = p.member(Job::Guard, Some(4));
    p.g_mut().follow(0, true);
    p.go(STREET, 0);
    p.gather();
    let at = p.game.player.unwrap();
    let thug = p.someone(1234, [at[0] + 8.0, at[1], at[2]]);
    p.change(thug, |x| (x.task, x.holds_fire, x.health, x.whole, x.guns) = (Task::Fight(PLAYER), true, 100_000, 100_000, vec![1]));
    (p.game.aimed, p.game.player_shoots) = (Some(thug), true);
    let id = p.body(key).unwrap().id;
    p.change(id, |x| x.holds_fire = true);
    p.seconds(4.0);
    assert_eq!(p.task(key), Task::Fight(thug), "{:#?}", p.game.log_text);
    let told = p.body(key).unwrap().told;
    p.seconds(10.0);
    assert_eq!(p.body(key).unwrap().told, told, "{:#?}", p.game.log_text);
    // Nothing at all for longer than that: once more.
    p.seconds(8.0);
    assert_eq!(p.body(key).unwrap().told, told + 1, "{:#?}", p.game.log_text);
    p.correct();
}

#[test]
fn whoever_follows_helps_the_player() {
    let mut p = Session::working(for_sale());
    let key = p.member(Job::Guard, Some(4));
    p.g_mut().follow(0, true);
    p.go(STREET, 0);
    p.gather();
    let thug = p.game.add_person(1234, [8.0, 0.0, 30.0], 0.0, false);
    (p.game.aimed, p.game.player_shoots) = (Some(thug), true);
    p.seconds(2.0);
    assert_eq!(p.body(key).unwrap().task, Task::Fight(thug), "{:#?}", p.game.log_text);
    (p.game.aimed, p.game.player_shoots) = (None, false);
    p.game.take_away(thug);
    // Shooting at a car is not a fight with anyone.
    p.game.vehicles.push(Vehicle { id: 77, model: 5, pos: [9.0, 0.0, 30.0], health: 1000, driver: None, drives: false, after: None, class: 1, lock: 1, lights: false, stolen: true, owned: false, awake: false });
    (p.game.aimed, p.game.player_shoots) = (Some(77), true);
    p.seconds(8.0);
    p.gather();
    let x = p.body(key).unwrap();
    assert!(x.task != Task::Fight(thug) && x.grouped);
    p.correct();
}

/// Nobody declared a war: the guards of a place of another gang come after the player.
#[test]
fn whoever_follows_answers_to_the_guards_who_come_after_the_player() {
    let place = of_a_gang();
    let mut p = Session::working(for_sale());
    let key = p.member(Job::Gather, Some(7));
    p.g_mut().follow(0, true);
    p.go(near(place, 6.0, 0.0), 0);
    p.gather();
    let at = near(place, 14.0, 0.0);
    let guard = p.game.add_person(1234, at, 0.0, false);
    let of_the_game = |p: &mut Session, side: u32, task: Task| p.game.people.iter_mut().filter(|x| x.id == guard).for_each(|x| (x.side, x.task) = (side, task));
    of_the_game(&mut p, 2_356_450_831, Task::Still);
    p.seconds(2.0);
    assert_ne!(p.body(key).unwrap().task, Task::Fight(guard), "a guard who minds their own business is left alone");
    // The police is not one of them: nobody of the gang shoots at an officer.
    of_the_game(&mut p, 2_761_840_924, Task::Fight(PLAYER));
    p.seconds(2.0);
    assert_ne!(p.body(key).unwrap().task, Task::Fight(guard));
    // Another one, who was never seen before.
    p.game.take_away(guard);
    let guard = p.game.add_person(1234, at, 0.0, false);
    p.change(guard, |x| (x.side, x.task) = (2_356_450_831, Task::Fight(PLAYER)));
    p.seconds(2.0);
    assert_eq!(p.body(key).unwrap().task, Task::Fight(guard), "{:#?}", p.game.log_text);
    // The police only stays out of the fights between gangs.
    p.game.wanted = true;
    p.seconds(2.0);
    assert!(p.game.wanted);
    p.game.take_away(guard);
    p.gather();
    p.correct();
}

/// VISE 1.1.0 can lose the home screen with the phone in the hand of the player: the app opens and works all the same.
#[test]
fn the_app_opens_with_the_home_screen_lost_by_vise() {
    let mut p = Session::working(for_sale());
    let lose = |p: &mut Session| {
        p.game.open_phone(FADED);
        p.seconds(1.0);
        p.game.lost = true;
        p.seconds(1.5);
    };
    lose(&mut p);
    assert_eq!(p.log_text("VISE lost sight of the home screen"), 1);
    p.key(BOTTOM);
    p.seconds(0.3);
    p.key(ENTER);
    p.seconds(1.0);
    assert_eq!((p.m.screen(), p.game.others_opened), (Some(Screen::Home), 0), "{:#?}", p.game.log_text);
    p.page(Screen::Business);
    p.key(BACK);
    p.seconds(0.5);
    assert_eq!((p.m.screen(), p.game.phone), (Some(Screen::Home), true));
    p.key(BACK);
    p.seconds(1.0);
    assert_eq!((p.m.screen(), p.game.phone), (None, true));
    // It opens again from the icon, and from there something is placed: the phone goes away by the hand of the player.
    p.key(ENTER);
    p.seconds(1.0);
    p.go(near(for_sale(), 6.0, 0.0), 0);
    p.page(Screen::Base);
    p.page(Screen::Furniture);
    p.choose(|a| *a == Act::Put(Thing::Shelf(0)));
    p.seconds(3.0);
    assert!(p.m.is_placing() && !p.game.phone, "{:#?}", p.game.log_text);
    p.key(BACK);
    p.seconds(6.0);
    // With another icon highlighted, what opens is of the game, and the mod stops following.
    lose(&mut p);
    p.key(ENTER);
    p.seconds(0.3);
    p.key(BOTTOM);
    p.key(ENTER);
    p.seconds(1.0);
    assert_eq!(p.m.screen(), None);
    p.game.phone = false;
    p.seconds(1.0);
    p.correct();
}

/// From the first icon of the home screen to ViceCrew's.
const TO_THE_APP: [u8; 5] = [BOTTOM, BOTTOM, BOTTOM, RIGHT, RIGHT];

/// VISE can lose the home screen at any moment, also before the first arrow: the app opens, closes and opens again all the
/// same, by the keyboard and by a pad.
#[test]
fn the_app_opens_wherever_the_highlight_was_when_vise_lost_it() {
    let mut p = Session::working(for_sale());
    for by_pad in [false, true] {
        for known in 0..=TO_THE_APP.len() {
            let what = format!("by pad {by_pad}, lost after {known} arrows");
            let press = |p: &mut Session, t: u8| match [TOP, BOTTOM, LEFT, RIGHT].iter().position(|x| *x == t) {
                _ if !by_pad => p.key(t),
                Some(i) => p.button(1 << i),
                None => p.button(if t == ENTER { 0x1000 } else { 0x2000 }),
            };
            let others = p.game.others_opened;
            p.game.open_phone_anew();
            p.seconds(0.5);
            TO_THE_APP[..known].iter().for_each(|t| press(&mut p, *t));
            p.game.lost = true;
            p.seconds(0.5);
            TO_THE_APP[known..].iter().for_each(|t| press(&mut p, *t));
            assert_eq!(p.game.highlight, APP);
            for n in 0..2 {
                p.seconds(0.4);
                press(&mut p, ENTER);
                p.seconds(1.0);
                assert_eq!(p.m.screen(), Some(Screen::Home), "{what}, opening {n}: {:#?}", p.game.log_text.iter().rev().take(9).collect::<Vec<_>>());
                press(&mut p, BOTTOM);
                p.seconds(0.4);
                press(&mut p, BACK);
                p.seconds(1.0);
                assert_eq!((p.m.screen(), p.game.phone, p.game.highlight), (None, true, APP), "{what}: Back closes the app and not the phone");
            }
            press(&mut p, BACK);
            p.seconds(1.0);
            assert_eq!((p.game.phone, p.game.others_opened), (false, others), "{what}");
            assert_eq!(p.game.leftovers(), [""; 0], "{what}");
            p.seconds(4.0);
            p.correct();
        }
    }
}

/// The app opened and closed with VISE knowing everything, and only then the home screen was lost.
#[test]
fn the_app_opens_again_after_vise_loses_the_home_screen() {
    let mut p = Session::working(for_sale());
    p.game.open_phone_anew();
    p.seconds(0.5);
    TO_THE_APP.iter().for_each(|t| p.key(*t));
    for lost in [false, true] {
        p.game.lost = lost;
        p.seconds(0.5);
        p.key(ENTER);
        p.seconds(1.0);
        assert_eq!(p.m.screen(), Some(Screen::Home), "lost {lost}: {:#?}", p.game.log_text);
        p.key(BACK);
        p.seconds(1.0);
        assert_eq!((p.m.screen(), p.game.phone), (None, true));
    }
    p.game.phone = false;
    p.seconds(1.0);
    p.correct();
}

/// The arrow that VISE never got to tell about: the home screen was lost right after it.
#[test]
fn an_arrow_pressed_as_vise_loses_the_home_screen_counts() {
    for last in 0..TO_THE_APP.len() {
        let mut p = Session::working(for_sale());
        p.game.says_late = true;
        p.game.open_phone_anew();
        p.seconds(0.5);
        TO_THE_APP[..last].iter().for_each(|t| p.key(*t));
        KEYS.with_borrow_mut(|k| k[TO_THE_APP[last] as usize] = true);
        p.frames(1);
        p.game.lost = true;
        p.frames(2);
        KEYS.with_borrow_mut(|k| k[TO_THE_APP[last] as usize] = false);
        p.frames(3);
        TO_THE_APP[last + 1..].iter().for_each(|t| p.key(*t));
        assert_eq!((p.game.highlight, p.game.held()), (APP, [1, 0, 0]), "arrow {last}: {:#?}", p.game.log_text);
        p.key(ENTER);
        p.seconds(1.0);
        assert_eq!(p.m.screen(), Some(Screen::Home));
        p.correct();
    }
}

/// With the home screen lost, the other apps are still the game's, and what the mod is not sure of is not ViceCrew.
#[test]
fn with_the_home_screen_lost_the_other_icons_belong_to_the_game() {
    let mut p = Session::working(for_sale());
    let begin = |p: &mut Session| {
        p.game.phone = false;
        p.seconds(5.0);
        assert_eq!(p.game.leftovers(), [""; 0]);
        p.game.open_phone_anew();
        p.game.others_opened = 0;
        p.seconds(0.5);
    };
    // The last opening ended on ViceCrew; this one begins on the first icon, and VISE never said so.
    p.open_on_phone();
    begin(&mut p);
    p.game.lost = true;
    p.seconds(0.5);
    p.key(ENTER);
    p.seconds(0.5);
    assert_eq!((p.m.screen(), p.game.others_opened), (None, 1), "{:#?}", p.game.log_text);
    // Another app is open now: the arrows are of that app.
    TO_THE_APP.iter().for_each(|t| p.key(*t));
    assert_eq!(p.game.held(), [0; 3]);
    // At the ends the highlight stays, and Right goes on to the next row.
    begin(&mut p);
    p.game.lost = true;
    p.seconds(0.5);
    [LEFT, TOP, RIGHT, RIGHT, RIGHT, RIGHT, BOTTOM, BOTTOM, BOTTOM, RIGHT, RIGHT].iter().for_each(|t| p.key(*t));
    assert_eq!((p.game.highlight, p.game.held()), (APP, [1, 0, 0]));
    // An arrow held for long may walk more than one icon in the game: from there on nothing is said to be ViceCrew.
    begin(&mut p);
    p.game.lost = true;
    p.seconds(0.5);
    TO_THE_APP[..4].iter().for_each(|t| p.key(*t));
    KEYS.with_borrow_mut(|k| k[RIGHT as usize] = true);
    p.seconds(1.0);
    KEYS.with_borrow_mut(|k| k[RIGHT as usize] = false);
    p.frames(3);
    assert_eq!(p.game.held(), [0; 3]);
    p.game.phone = false;
    p.seconds(1.0);
    p.correct();
}

/// With a window of the mod open over the phone, the arrows are of the window: the highlight of the phone stays, and the
/// mod still knows where it is when VISE does not.
#[test]
fn the_arrows_of_a_window_do_not_reach_the_phone_behind_it() {
    for lost in [false, true] {
        let mut p = Session::working(for_sale());
        let s = p.g().spot(Thing::Shelf(0)).unwrap();
        p.go([s.x, s.y - 1.5, s.z + 1.0], 0);
        p.game.dots.iter_mut().filter(|b| b.text.contains("PRODUCT SHELF")).for_each(|b| b.complete = true);
        p.frames(3);
        p.game.dots.iter_mut().for_each(|b| b.complete = false);
        p.game.open_phone(APP);
        p.seconds(1.0);
        p.game.lost = lost;
        p.seconds(0.5);
        assert!(p.m.screen().is_some_and(|s| !s.on_phone()), "{:?} {:#?}", p.m.screen(), p.game.log_text);
        [RIGHT, TOP, LEFT, LEFT].iter().for_each(|t| p.key(*t));
        p.key(BACK);
        // The arrow right after Back is still of the window.
        p.key(RIGHT);
        p.seconds(1.0);
        assert_eq!((p.m.screen(), p.game.highlight), (None, APP), "lost {lost}: {:#?}", p.game.log_text);
    }
}

/// The phone waits for VISE to hear that the old home screen is gone, and opens for whoever asked in the meantime.
#[test]
fn the_phone_asked_for_too_soon_opens_a_little_later() {
    const UP: u16 = 0x0001;
    let mut p = Session::working(for_sale());
    let close = |p: &mut Session| {
        p.game.open_phone(APP);
        p.seconds(2.0);
        p.game.phone = false;
        p.seconds(1.0);
    };
    BUTTONS.set(Some(0));
    close(&mut p);
    BUTTONS.set(Some(UP));
    p.frames(3);
    BUTTONS.set(Some(0));
    p.seconds(1.0);
    assert_eq!((p.game.phone, p.game.phone_asked), (false, 0), "VISE would lose it");
    p.seconds(1.5);
    assert_eq!((p.game.phone, p.game.phone_asked), (true, 1), "{:#?}", p.game.log_text);
    // Nobody asked: it stays where it is.
    close(&mut p);
    p.seconds(6.0);
    assert_eq!((p.game.phone, p.game.phone_asked), (false, 1));
    p.correct();
}

#[test]
fn the_mod_speaks_the_language_of_the_game_and_changes_with_it() {
    let mut p = Session::working(for_sale());
    p.member(Job::Guard, None);
    p.seconds(8.0);
    assert!(p.game.dots.iter().any(|b| b.text == "PRODUCT SHELF"), "{:?}", p.game.dots);
    p.game.texts.remove(&SHOWER);
    p.game.texts.insert(GAME_WORD, "Jogo".into());
    // The names of its places and gangs, as the game has them.
    p.game.texts.insert(PLACES[for_sale()].key, "Depósito do Zé".into());
    p.game.texts.insert(FACTIONS[7].key, "Irmãos Guardia".into());
    let before = p.game.saves.clone();
    p.seconds(8.0);
    assert_eq!((p.log_text("language: en"), p.log_text("language: pt-BR")), (1, 1), "{:#?}", p.game.log_text);
    assert!(p.game.dots.iter().any(|b| b.text == "ESTANTE DE PRODUTOS"), "{:?}", p.game.dots);
    assert_eq!(p.game.contacts.values().next().unwrap().1, "1 pessoa");
    let crown = p.game.icons.iter().find(|i| is_crown(i.style)).unwrap();
    assert!(p.words(crown).contains("~n~Depósito do Zé é a sede da Os Caras."), "{}", p.words(crown));
    assert_eq!(p.log_text("2 of 139 names come from the game"), 1, "{:#?}", p.game.log_text);
    assert!(p.game.answers.iter().any(|a| a == "Todo mundo vendendo"), "{:?}", p.game.answers);
    assert_eq!(p.game.saves, before, "the save does not depend on the language");
    p.open_on_phone();
    p.paint();
    p.correct();
}

#[test]
fn the_crown_is_alone_on_the_map_and_the_games_own_icon_comes_back_when_it_leaves() {
    let (place, other) = (for_sale(), of_a_gang());
    let mut p = Session::working(place);
    p.seconds(3.0);
    assert_eq!(p.without_icon(), [place]);
    // The numbers of the card follow the gang, in the same icon and under the same key.
    let crown = |p: &Session| p.game.icons.iter().find(|i| is_crown(i.style)).cloned().unwrap();
    let (first, texts) = (crown(&p), p.game.texts.len());
    for cash in [12_345, 678] {
        p.g_mut().cash = cash;
        p.seconds(1.0);
        assert!(p.words(&crown(&p)).contains("headquarters"), "{}", p.words(&crown(&p)));
    }
    assert_eq!((crown(&p), p.game.texts.len()), (first, texts));
    // The game brings its own back by itself: it goes away again.
    p.game.hidden.clear();
    p.seconds(2.0);
    assert_eq!(p.without_icon(), [place]);
    // A mission of the story, with nothing of the gang in the world.
    p.game.mission = true;
    p.seconds(3.0);
    assert!(p.without_icon().is_empty() && p.game.icons.is_empty());
    p.game.mission = false;
    p.seconds(3.0);
    assert_eq!(p.without_icon(), [place]);
    // One more place, and then without it.
    let owner = p.g().owners[other];
    for (of, mut hidden) in [(OURS, vec![place, other]), (owner, vec![place])] {
        p.g_mut().owners[other] = of;
        p.seconds(3.0);
        hidden.sort();
        assert_eq!(p.without_icon(), hidden);
    }
    // One the game had already taken away stays as the game wants it.
    p.game.hidden.insert(PLACES[other].id);
    p.g_mut().owners[other] = OURS;
    p.seconds(2.0);
    p.g_mut().owners[other] = owner;
    p.seconds(2.0);
    assert_eq!(p.without_icon().len(), 2);
    p.game.hidden.remove(&PLACES[other].id);
    // Without the mod, everything is as the game has it.
    p.m.shut_down(true);
    assert!(p.without_icon().is_empty());
    assert!(p.game.overridden.is_empty(), "{:?}", p.game.overridden);
}

/// Asked for by the player: only one icon to choose, the one of the game, as in the story.
#[test]
fn a_place_the_player_knows_keeps_the_icon_of_the_game_with_the_crown_on_it() {
    let (place, other) = (for_sale(), of_a_gang());
    let mut p = Session::working(place);
    p.game.explored = (0..PLACES.len()).collect();
    p.seconds(4.0);
    assert_eq!((p.dressed(), p.without_icon().len(), p.icons()), (vec![place], 0, 0), "{:#?}", p.game.log_text);
    assert_eq!(p.of_the_story().len(), 37, "the others are as they were");
    // The other places of the same gang keep its figure.
    let same: Vec<usize> = (0..PLACES.len()).filter(|i| PLACES[*i].owner == PLACES[other].owner && PINS[*i] != Pin::Nothing).collect();
    p.g_mut().owners[other] = OURS;
    p.seconds(4.0);
    assert!(same.len() > 1 && p.dressed().contains(&other) && p.of_the_story().len() == 36 && p.game.swaps.is_empty(), "{:?}", p.dressed());
    // Near the place the game puts its own colors back, and sometimes makes the icon again: the crown returns.
    p.game.official.get_mut(&other).unwrap().wears = vec![OF_THE_STORY];
    p.game.official.get_mut(&place).unwrap().number = None;
    p.seconds(5.0);
    assert_eq!(p.dressed().len(), 2, "{:?}", p.game.official);
    // Another color.
    let before = p.g().color;
    p.g_mut().color = (before + 1) % COLORS.len() as u8;
    p.seconds(5.0);
    assert_eq!((p.dressed().len(), p.icons()), (2, 0), "{:?}", p.game.official);
    // It is lost: as in the story.
    p.g_mut().owners[other] = 0;
    p.seconds(4.0);
    assert!(p.dressed() == [place] && p.of_the_story().contains(&other) && p.icons() == 0, "{:?}", p.game.official);
    // Another save: the game makes all of them again.
    p.load();
    p.seconds(5.0);
    let mut both = vec![place, other];
    both.sort();
    assert_eq!((p.dressed(), p.icons()), (both, 0), "the save is from before the loss: {:#?}", p.game.log_text);
    p.correct();
    // The colors go on it only once, whatever the frame it comes back in.
    for shift in 0..8 {
        p.g_mut().owners[other] = 0;
        p.seconds(3.0);
        p.frames(shift);
        p.g_mut().owners[other] = OURS;
        p.seconds(4.0);
        assert!(p.dressed().len() == 2 && p.game.errors.is_empty(), "{shift}: {:?} {:?}", p.game.errors, p.game.official);
    }
    // Without the mod, the game has all of its icons with its own colors.
    p.m.shut_down(true);
    (0..20).for_each(|_| p.game.next_frame());
    let plain = p.game.official.values().filter(|o| o.number.is_some() && o.wears == [OF_THE_STORY]).count();
    assert_eq!((plain, p.game.swaps.len(), p.without_icon().len()), (38, 0, 0), "{:?}", p.game.official);
}

/// The mod takes a moment to notice that another save came in. The crown it puts on an icon in the meantime is already in the
/// new world, where the place may not be of the gang.
#[test]
fn the_crown_does_not_stay_from_the_moment_another_save_comes_in() {
    let (place, other) = (for_sale(), of_a_gang());
    let mut p = Session::working(place);
    p.game.explored = (0..PLACES.len()).collect();
    p.seconds(8.0);
    for shift in 0..75 {
        p.g_mut().owners[other] = OURS;
        p.seconds(0.5);
        p.frames(shift);
        p.game.new_world();
        p.seconds(6.0);
        let ours: Vec<usize> = (0..PLACES.len()).filter(|i| p.g().owners[*i] == OURS).collect();
        assert_eq!((p.dressed(), p.without_icon().len(), p.icons()), (ours, 0, 0), "{shift}: {:?} {:#?}", p.game.official, p.game.log_text);
        p.g_mut().owners[other] = 0;
        p.seconds(6.0);
        assert_eq!(p.dressed(), [place], "{shift}");
    }
    p.correct();
}

/// The same with the lines of a door: one that nobody answers to would stay on the screen.
#[test]
fn no_line_of_a_door_stays_from_the_moment_another_save_comes_in() {
    let mut p = Session::with_flat();
    p.outside();
    p.seconds(1.0);
    p.press_prompt(TO_FIT);
    p.seconds(4.0);
    p.write("1234");
    p.key(ENTER);
    p.seconds(8.0);
    for shift in 0..10 {
        p.seconds(3.0);
        assert_eq!(p.options(), [TO_OPEN, KEEP_CLOSED, TAKE_OFF], "{shift}: {:#?}", p.game.log_text);
        p.frames(shift);
        p.game.new_world();
        p.seconds(3.0);
        assert!(p.game.options.len() == 3 && p.game.errors.is_empty(), "{shift}: {} lines, {:?} {:#?}", p.game.options.len(), p.game.errors, p.game.log_text);
    }
    p.correct();
}

/// The game keeps to itself what it did not show yet, and two of the places have no icon at all.
#[test]
fn where_the_game_has_no_icon_ready_the_mod_puts_its_own() {
    let place = for_sale();
    let none = (0..PLACES.len()).find(|i| PINS[*i] == Pin::Nothing).unwrap();
    let front = (0..PLACES.len()).find(|i| PINS[*i] == Pin::Front).unwrap();
    let mut p = Session::working(place);
    p.game.explored = [none, front].into();
    for i in [none, front] {
        p.g_mut().owners[i] = OURS;
    }
    p.seconds(5.0);
    let mut hidden = vec![place, none];
    hidden.sort();
    assert_eq!((p.dressed(), p.without_icon(), p.icons()), (vec![front], hidden, 2), "{:#?}", p.game.log_text);
    // The player gets to know it, and the icon of the mod gives way.
    p.game.explored.insert(place);
    p.seconds(6.0);
    assert_eq!((p.dressed().len(), p.without_icon(), p.icons()), (2, vec![none], 1), "{:#?}", p.game.log_text);
    // Inside some places the game takes its icon off the map: the crown of the mod is there until it comes back, and the mod
    // does not touch what is not there.
    p.game.off_the_map = vec![place];
    p.seconds(8.0);
    assert_eq!((p.dressed(), p.without_icon(), p.icons()), (vec![front], vec![none], 2), "{:#?}", p.game.log_text);
    p.game.off_the_map.clear();
    p.seconds(8.0);
    assert_eq!((p.dressed().len(), p.without_icon(), p.icons()), (2, vec![none], 1), "{:#?}", p.game.log_text);
    // One that never comes back: the mod gives up on it, and only its own is there.
    let mut p = Session::working(place);
    p.game.explored = [place, front].into();
    p.game.official.insert(place, Official { number: None, figure: 0, wears: vec![], due: i32::MAX, times: 0 });
    p.seconds(20.0);
    assert_eq!((p.without_icon(), p.icons(), p.game.swaps.len()), (vec![], 1, 0), "{:#?}", p.game.log_text);
    p.correct();
}

/// The game never takes the color: the mod tries a few times and stays with its own icon.
#[test]
fn an_icon_that_never_takes_the_crown_is_left_alone() {
    let place = for_sale();
    let mut p = Session::working(place);
    // There is always some other icon of the game on the map.
    let other = (0..PLACES.len()).find(|i| PINS[*i] == Pin::Front).unwrap();
    (p.game.explored, p.game.no_colors) = ([place, other].into(), true);
    p.seconds(60.0);
    assert_eq!((p.game.refused, p.dressed(), p.without_icon(), p.icons()), (3, vec![], vec![place], 1), "{:#?}", p.game.log_text);
    p.correct();
}

/// The card of the game, with the words of the gang: the scripts ask for one text at a time, and then say that a field of the
/// card changed.
#[test]
fn the_card_of_the_game_says_what_the_gang_has_there() {
    let place = for_sale();
    let mut p = Session::with_table(std::mem::size_of::<WholeHost>());
    p.game.explored = [place].into();
    p.m.listen();
    p.settle_at(place);
    p.g_mut().cash = 12_345;
    p.g_mut().stock.guns[0] = 1;
    p.seconds(5.0);
    assert_eq!(p.dressed(), [place], "{:#?}", p.game.log_text);
    let words: extern "C" fn(*mut u64, u32, u32, *const u8, *mut c_void, *mut c_void) = unsafe { std::mem::transmute(p.game.hooks[&0x175_93E0]) };
    let told: extern "C" fn(u64) = unsafe { std::mem::transmute(p.game.hooks[&0x151_7F10]) };
    let mut hole = 0u64;
    let mut say = |key: u32| {
        let mut out = 0;
        words(&mut out, 0, key, std::ptr::null(), &mut hole as *mut u64 as *mut c_void, &mut hole as *mut u64 as *mut c_void);
        (out as u32, out >> 32)
    };
    // The card, as the scripts have it: what it is comes first, and the picture and the name are among the rest.
    let kind = [0u64, 0, 0, 0x5993_81D5];
    let mut card = [0u64; 40];
    card[0] = kind.as_ptr() as u64;
    let start = card.as_mut_ptr();
    let field = |n: usize| unsafe { start.add(n) };
    let (picture, name) = (field(7), field(10));
    let shows = || unsafe { std::ptr::read_volatile(picture) };
    let name_of = |i: usize| NAMES.iter().find(|n| n.1 as usize == i).unwrap().0;
    let other = of_a_gang();
    for picture_first in [true, false, true] {
        for (i, own) in [(place, 0xAAAA_u64), (other, 0xBBBB), (place, 0xAAAA), (place, 0xAAAA), (other, 0xBBBB)] {
            let give = || {
                unsafe { std::ptr::write_volatile(picture, own) };
                told(picture as u64);
            };
            if picture_first {
                give();
            }
            let first = say(name_of(i));
            told(name as u64);
            if !picture_first {
                give();
            }
            let rest = [0x1234_5678, 0x3E80_3701, 0x11FD_5156, 0xF8ED_5872, 0x5AE3_01AA, 0xD939_6D3E, 0xFB6A_E6B1].map(&mut say);
            if i == other {
                assert_eq!((first, shows()), ((name_of(i), 1), own));
                assert!(rest.iter().all(|r| r.1 == 1) && rest[0].0 == 0x1234_5678);
                continue;
            }
            assert!(shows() != own && p.game.images.contains_key(&shows()), "{:X}", shows());
            let text = |k: (u32, u64)| p.game.overridden.get(&k.0).cloned().unwrap_or_default();
            assert_eq!((text(first), first.1), (p.g().call().to_string(), 0), "the holes are of the text of the game");
            assert!(text(rest[0]).contains("is the headquarters of"), "{}", text(rest[0]));
            // Nobody on guard, in the words of the game; its name for the line stays.
            assert_eq!((rest[1].0, rest[2]), (0x548D_0BEC, (0x11FD_5156, 1)));
            assert_eq!([3, 4, 5, 6].map(|n| text(rest[n])), ["".to_string(), "Work".into(), "~BLIP_WEAPON_PISTOL~".into(), "Has".into()]);
            assert_eq!(rest[3].0, 0x717F_A2B8, "nothing to sell");
        }
    }
    // With the card of the headquarters on the screen, a picture of something else changes.
    say(name_of(place));
    told(name as u64);
    let _ = [0x1234_5678, 0x3E80_3701, 0x11FD_5156, 0xF8ED_5872, 0x5AE3_01AA, 0xD939_6D3E, 0xFB6A_E6B1].map(&mut say);
    let mut thing = [0u64; 40];
    let another = [0u64, 0, 0, 0x1111_1111];
    (thing[0], thing[7]) = (another.as_ptr() as u64, 0xDDDD);
    let thing = thing.as_mut_ptr();
    told(unsafe { thing.add(7) } as u64);
    assert_eq!(unsafe { std::ptr::read_volatile(thing.add(7)) }, 0xDDDD);
    // A shop, whose name the mod does not know, right after a place of the gang.
    unsafe { std::ptr::write_volatile(picture, 0xCCCC) };
    told(picture as u64);
    assert_eq!(say(0x5555_0000), (0x5555_0000, 1));
    told(name as u64);
    assert_eq!(shows(), 0xCCCC);
    // What is not the card is left alone, wherever it is.
    say(name_of(place));
    for n in [0, 0x38, 0xFFF, u64::MAX - 7, kind.as_ptr() as u64] {
        told(n);
    }
    // Without the mod the texts are the game's.
    p.m.shut_down(true);
    assert_eq!(say(name_of(place)), (name_of(place), 1));
    p.correct();
}

#[test]
fn placing_can_be_canceled_and_keeps_the_old_place() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.seconds(3.0);
    let old = p.g().things;
    for case in 0..3 {
        p.pick_up(Act::Put(Thing::Shelf(0)));
        p.seconds(2.0);
        assert!(p.m.is_placing());
        (0..5).for_each(|_| p.key(RIGHT));
        match case {
            0 => p.key(BACK),
            1 => p.go(near(place, 40.0, 0.0), 0),
            _ => {
                p.game.player = None;
                p.seconds(1.0);
                p.go(PLACES[place].pos, 0);
            }
        }
        assert!(!p.m.is_placing(), "case {case}");
        assert_eq!(p.g().things, old);
        p.go(PLACES[place].pos, 0);
        p.seconds(4.0);
        assert_eq!(p.count(SHELF), 1);
    }
    p.correct();
}

// The phone --------------------------------------------------------------------------------------------------------

/// A player at the headquarters, with a phone that behaves this way.
fn with_phone(manner: impl FnOnce(&mut Style)) -> Session {
    let mut p = Session::at(for_sale());
    manner(&mut p.game.manner);
    p
}

#[test]
fn the_app_shows_on_the_phone_glass_and_gives_it_back() {
    let mut p = with_phone(|_| {});
    p.open_on_phone();
    p.paint();
    assert_eq!(p.m.route(), Some(Route::Glass));
    assert_eq!((p.game.on_glass(), p.game.loose()), (2, 0), "nothing outside the phone");
    p.page(Screen::Business);
    p.paint();
    // Back changes the page, and on the home page closes the app; the phone stays open on the home screen.
    p.key(BACK);
    p.seconds(0.5);
    assert_eq!((p.m.screen(), p.game.phone), (Some(Screen::Home), true));
    p.key(BACK);
    p.seconds(1.0);
    assert_eq!((p.m.screen(), p.game.phone), (None, true));
    assert_eq!(p.game.leftovers_on_icon(), [""; 0]);
    assert!(p.game.panel.is_none(), "the mod's screen leaves the game");
    // Without the app, Back belongs to the phone again.
    p.key(BACK);
    p.seconds(0.5);
    assert!(!p.game.phone);
    p.correct();
}

#[test]
fn the_symbol_shows_on_the_glass_while_the_app_opens() {
    let mut p = with_phone(|_| {});
    let symbol: Vec<u64> = vicecrew_core::painting::paint_splash(p.g()).iter().skip(1).map(|c| content(&c.canvas.px)).collect();
    p.tap_app();
    let mut phases = vec![];
    for _ in 0..45 {
        p.frames(1);
        std::thread::sleep(std::time::Duration::from_millis(if p.m.is_painting() { 120 } else { 10 }));
        let v = p.game.seen();
        let phase = if v.is_empty() { "nothing" } else if v == symbol { "symbol" } else { "app" };
        if phases.last() != Some(&phase) {
            phases.push(phase);
        }
    }
    if phases[0] == "nothing" {
        phases.remove(0);
    }
    assert_eq!(phases, ["symbol", "app"]);
    p.correct();
}

const A: u16 = 0x1000;
const B: u16 = 0x2000;
const X: u16 = 0x4000;
const Y: u16 = 0x8000;
const LB: u16 = 0x0100;
const RB: u16 = 0x0200;
const D_PAD: [u16; 4] = [1, 2, 4, 8];

/// A pad XInput does not know, and the app that keeps the phone's Back to itself: without hearing it from the game or from
/// the phone, nobody would get out.
#[test]
fn back_to_the_phone_with_a_pad_only_the_game_reads() {
    for families in 0..=7 {
        let mut p = with_phone(|j| j.families = families);
        p.game.open_phone(APP);
        p.seconds(1.0);
        p.button(A);
        assert_eq!(p.m.screen(), Some(Screen::Home), "families {families}: A opens the app");
        p.wait_for_symbol();
        p.seconds(1.0);
        p.button(B);
        p.seconds(1.0);
        assert_eq!((p.m.screen(), p.game.phone), (None, true), "families {families}: B gives the phone back");
        assert_eq!(p.game.leftovers_on_icon(), [""; 0]);
        // Each press is one step, although the pad, the game and VISE all tell about it.
        p.button(A);
        p.wait_for_symbol();
        p.seconds(1.0);
        let rows = p.m.menu().rows(p.g());
        let to = if families == 0 { 0 } else { rows.iter().position(|r| r.act == Act::Go(Screen::Shop)).unwrap() };
        (0..to).for_each(|_| p.button(D_PAD[1]));
        assert_eq!(p.m.menu().cursor(), to);
        p.button(A);
        p.seconds(1.0);
        let Act::Go(page) = rows[to].act else { panic!("{:?}", rows[to]) };
        assert_eq!(p.m.screen(), Some(page), "families {families}");
        p.button(B);
        p.seconds(1.0);
        assert_eq!(p.m.screen(), Some(Screen::Home), "families {families}");
        p.button(B);
        p.seconds(1.0);
        assert_eq!((p.m.screen(), p.game.phone), (None, true), "families {families}");
        p.button(B);
        p.seconds(1.0);
        assert!(!p.game.phone, "families {families}: on the home screen, B puts the phone away");
        p.correct();
    }
}

/// From the name of the gang to a fight without touching the keyboard, with a pad only the game reads and with one of XInput.
#[test]
fn everything_by_pad() {
    for by_xinput in [false, true] {
        let place = for_sale();
        let mut p = Session::new();
        let button = |p: &mut Session, b: u16| {
            if by_xinput {
                BUTTONS.set(Some(b));
                p.frames(3);
                BUTTONS.set(Some(0));
                p.frames(3);
            } else {
                p.button(b);
            }
        };
        let choose = |p: &mut Session, what: &dyn Fn(&Act) -> bool| {
            let rows = p.m.menu().rows(p.g());
            let to = rows.iter().position(|r| what(&r.act)).unwrap_or_else(|| panic!("no such row at {:?}: {rows:#?}", p.m.screen()));
            for _ in 0..rows.len() {
                if p.m.menu().cursor() == to {
                    break;
                }
                button(p, D_PAD[1]);
            }
            assert_eq!(p.m.menu().cursor(), to, "{by_xinput} {:?}", p.m.screen());
            button(p, A);
            p.seconds(0.6);
        };
        let open = |p: &mut Session| {
            p.game.open_phone(APP);
            p.seconds(1.0);
            button(p, A);
            p.wait_for_symbol();
            p.seconds(0.5);
        };
        BUTTONS.set(by_xinput.then_some(0));
        p.seconds(3.0);
        p.go(near(place, 10.0, 0.0), 0);
        p.game.wallet = 9_000_000;
        // The name, on the keyboard of the screen, and out of it.
        open(&mut p);
        assert_eq!(p.m.screen(), Some(Screen::Start));
        choose(&mut p, &|a| *a == Act::Go(Screen::Name));
        assert_eq!(p.m.screen(), Some(Screen::Name));
        button(&mut p, B);
        assert_eq!(p.m.screen(), Some(Screen::Start), "B leaves the page of the name");
        p.seconds(0.6);
        choose(&mut p, &|a| *a == Act::Go(Screen::Name));
        for b in [A, D_PAD[3], A, D_PAD[3], A] {
            button(&mut p, b);
        }
        assert_eq!(p.m.menu().draft, "123", "{by_xinput}");
        // Up from the first line of the keyboard is the button to save.
        button(&mut p, D_PAD[0]);
        button(&mut p, A);
        p.seconds(0.6);
        assert_eq!((p.m.screen(), p.g().name.clone()), (Some(Screen::Start), "123".to_string()));
        choose(&mut p, &|a| *a == Act::Found);
        assert!(p.g().founded);
        // The places, on the whole screen, and the photos of one.
        choose(&mut p, &|a| *a == Act::Go(Screen::Base));
        choose(&mut p, &|a| *a == Act::Full(Screen::Places));
        p.seconds(1.5);
        assert_eq!((p.m.screen(), p.game.phone), (Some(Screen::Places), false));
        button(&mut p, RB);
        button(&mut p, LB);
        assert_eq!(p.m.screen(), Some(Screen::Places));
        choose(&mut p, &|a| *a == Act::Go(Screen::Place(place as u8)));
        button(&mut p, Y);
        button(&mut p, X);
        choose(&mut p, &|a| *a == Act::BuyPlace(place as u8));
        p.seconds(1.0);
        assert_eq!(p.g().turf(), 1, "{:?}", p.m.message());
        for _ in 0..3 {
            if p.m.screen().is_some() {
                button(&mut p, B);
                p.seconds(0.6);
            }
        }
        assert_eq!(p.m.screen(), None);
        // A piece of furniture, placed by the pad.
        open(&mut p);
        choose(&mut p, &|a| *a == Act::Go(Screen::Base));
        choose(&mut p, &|a| *a == Act::Go(Screen::Furniture));
        choose(&mut p, &|a| *a == Act::Put(Thing::Shelf(0)));
        p.seconds(2.5);
        assert!(p.m.is_placing() && !p.game.phone);
        for b in [D_PAD[0], D_PAD[2], RB, X, Y] {
            button(&mut p, b);
        }
        button(&mut p, A);
        assert!(!p.m.is_placing() && p.g().spot(Thing::Shelf(0)).is_some());
        p.seconds(3.0);
        // People: found by the phone, asked by facing them, and talked to.
        open(&mut p);
        choose(&mut p, &|a| *a == Act::Go(Screen::Crew));
        choose(&mut p, &|a| *a == Act::Scout);
        for _ in 0..4 {
            if p.game.phone {
                button(&mut p, B);
                p.seconds(0.7);
            }
        }
        assert_eq!((p.m.screen(), p.game.phone), (None, false), "all the way out with B");
        p.seconds(20.0);
        let id = p.game.of_mod()[0].id;
        p.face(id);
        p.press_option("Recruit");
        p.stop_facing();
        assert_eq!(p.g().crew.len(), 1);
        p.gather();
        p.look_at(id);
        p.press_option("Talk");
        p.stop_facing();
        assert_eq!(p.m.screen(), Some(Screen::Talk(0)));
        p.seconds(0.5);
        button(&mut p, B);
        p.seconds(0.6);
        assert_eq!(p.m.screen(), None);
        assert_eq!(p.game.leftovers(), [""; 0]);
        assert_eq!(p.log_text("heard from XInput") > 0, by_xinput, "{:#?}", p.game.log_text);
        p.correct();
    }
}

/// Steam presses keys of the keyboard for the pad when the game was not opened by it: A is Enter, B is Esc, LB is Left Ctrl.
#[test]
fn a_program_that_presses_keys_for_the_pad() {
    for by_xinput in [false, true] {
        let place = for_sale();
        let mut p = Session::working(place);
        BUTTONS.set(by_xinput.then_some(0));
        p.go(near(place, 3.0, 2.5), 0);
        p.seconds(3.0);
        let both = |p: &mut Session, b: u16, key: u8| {
            BUTTONS.set(by_xinput.then_some(b));
            GAME_PAD.set(if by_xinput { 0 } else { b });
            p.frames(1);
            KEYS.with_borrow_mut(|k| k[key as usize] = true);
            p.frames(15);
            BUTTONS.set(by_xinput.then_some(0));
            GAME_PAD.set(0);
            p.frames(1);
            KEYS.with_borrow_mut(|k| k[key as usize] = false);
            p.seconds(0.5);
        };
        p.open_on_phone();
        p.seconds(0.5);
        let first = p.m.menu().rows(p.g())[0].act;
        both(&mut p, A, ENTER);
        assert_eq!(p.m.screen(), Some(if let Act::Go(s) | Act::Full(s) = first { s } else { panic!("{first:?}") }), "one press, one step");
        both(&mut p, B, 0x1B);
        assert_eq!(p.m.screen(), Some(Screen::Home), "{by_xinput}");
        if by_xinput {
            // On the phone, which hears the key by itself.
            let before = std::mem::replace(&mut p.game.back_key, 0xA2);
            both(&mut p, LB, 0xA2);
            assert_eq!((p.m.screen(), p.game.phone), (Some(Screen::Home), true), "LB is not Back on the phone either");
            p.game.back_key = before;
            p.choose(|a| *a == Act::Full(Screen::Places));
            p.seconds(1.5);
            BUTTONS.set(Some(0));
            both(&mut p, RB, 0x12);
            both(&mut p, LB, BACK);
            assert_eq!(p.m.screen(), Some(Screen::Places), "LB is the tab before, not the key of Back");
        }
        both(&mut p, B, 0x1B);
        assert_eq!(p.m.screen(), None, "{by_xinput}");
        p.correct();
    }
}

/// The drawings follow what is in the player's hands, also in the middle of a screen.
#[test]
fn from_the_keyboard_to_the_pad_and_back() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.go(near(place, 3.0, 2.5), 0);
    p.seconds(3.0);
    p.press_prompt("PRODUCT SHELF");
    p.seconds(0.5);
    assert_eq!((p.m.screen(), p.m.pad()), (Some(Screen::Piece(Thing::Shelf(0))), None));
    // The wheel of the mouse: the list moves, the drawings stay.
    p.button(D_PAD[1]);
    assert_eq!(p.m.pad(), None);
    p.button(RB);
    assert_eq!(p.m.pad(), Some(Pad::PlayStation));
    p.button(D_PAD[1]);
    assert_eq!(p.m.pad(), Some(Pad::PlayStation));
    // The keyboard reaches the game as if it were a pad: the drawings are the keys, always.
    for t in [0x51, 0x45, TOP, BOTTOM] {
        KEYS.with_borrow_mut(|k| k[t as usize] = true);
        for _ in 0..20 {
            p.frames(1);
            assert_eq!(p.m.pad(), None, "{t:02X} down");
        }
        KEYS.with_borrow_mut(|k| k[t as usize] = false);
        for _ in 0..20 {
            p.frames(1);
            assert_eq!(p.m.pad(), None, "{t:02X} up");
        }
    }
    BUTTONS.set(Some(0));
    p.seconds(9.0);
    BUTTONS.set(Some(D_PAD[1]));
    p.frames(2);
    assert_eq!(p.m.pad(), Some(Pad::Xbox));
    BUTTONS.set(Some(0));
    p.seconds(0.5);
    p.key(BACK);
    assert_eq!((p.m.pad(), p.m.screen()), (None, None));
    p.correct();
}

/// The game never lets go of one of its actions: the menu still opens, works and closes, and gives the controls back.
#[test]
fn an_action_the_game_never_lets_go_of() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.go(near(place, 3.0, 2.5), 0);
    p.seconds(3.0);
    GAME_PAD.set(D_PAD[0] | Y);
    p.press_prompt("PRODUCT SHELF");
    p.seconds(0.5);
    assert_eq!(p.m.screen(), Some(Screen::Piece(Thing::Shelf(0))));
    // The same pad still closes it, with the two of them down all along.
    p.frames(3);
    GAME_PAD.set(D_PAD[0] | Y | B);
    p.frames(3);
    GAME_PAD.set(D_PAD[0] | Y);
    p.seconds(1.0);
    assert_eq!(p.m.screen(), None);
    p.game.disabled = 0;
    p.seconds(1.0);
    assert_eq!(p.game.disabled, 0, "the game has its controls back");
    p.correct();
}

#[test]
fn any_phone_in_the_game_works() {
    for (i, name) in ["current action", "main hand", "right hand", "left hand"].into_iter().enumerate() {
        for other_thing in [false, true] {
            let mut p = with_phone(|j| (j.lookup, j.other_thing) = (i, other_thing));
            p.open_on_phone();
            p.paint();
            assert_eq!((p.m.route(), p.game.on_glass(), p.game.loose()), (Some(Route::Glass), 2, 0), "{name}: {:#?}", p.game.log_text);
            p.put_phone_away();
            p.seconds(1.0);
            assert_eq!(p.game.leftovers(), [""; 0], "{name}");
            p.correct();
        }
    }
    let mut p = with_phone(|j| j.no_object = true);
    p.open_on_phone();
    p.paint();
    assert_eq!((p.m.route(), p.game.loose(), p.game.on_glass()), (Some(Route::Screen), 3, 0), "{:#?}", p.game.log_text);
    p.correct();
}

/// The app gives way to a big screen: until the phone is down, the arrows do not reach the icons behind it.
#[test]
fn the_arrows_do_nothing_while_the_phone_goes_down() {
    let mut p = with_phone(|j| j.lowers = 0);
    p.open_on_phone();
    p.choose(|a| *a == Act::Full(Screen::Places));
    assert_eq!((p.m.screen(), p.game.phone), (None, true));
    p.key(LEFT);
    assert_eq!(p.game.highlight, APP, "{:#?}", p.game.log_text);
    p.game.phone = false;
    p.seconds(2.0);
}

#[test]
fn what_opens_outside_lowers_the_phone_any_way_that_works() {
    for lowers in 0..=4 {
        let mut p = with_phone(|j| j.lowers = lowers);
        p.open_on_phone();
        p.choose(|a| *a == Act::Full(Screen::Places));
        p.seconds(6.0);
        if lowers == 0 {
            // No way works: it opens anyway, or gives up, but holds nothing.
            p.game.phone = false;
            p.seconds(2.0);
        }
        if p.m.screen().is_some() {
            assert_eq!(p.m.screen(), Some(Screen::Places), "{lowers}");
            p.paint();
            assert!(p.game.loose() > 2);
            p.key(BACK);
        }
        p.seconds(1.0);
        assert_eq!((p.m.screen(), p.game.leftovers()), (None, vec![]), "{lowers}: {:#?}", p.game.log_text);
        p.correct();
    }
}

#[test]
fn changing_saves_and_leaving_leave_nothing_held() {
    for case in 0..4 {
        let mut p = with_phone(|j| j.lowers = 0);
        p.member(Job::Guard, None);
        p.seconds(8.0);
        p.open_on_phone();
        p.page(Screen::Shop);
        p.paint();
        assert!(!p.game.leftovers().is_empty());
        match case {
            0 => {
                p.game.new_world();
                p.seconds(2.0);
            }
            1 => {
                p.game.player = None;
                p.seconds(2.0);
            }
            2 => {
                p.game.leaving = true;
                p.m.shut_down(false);
                p.game.hand = None;
            }
            _ => p.m.shut_down(true),
        }
        assert_eq!(if case == 0 { p.game.leftovers_on_icon() } else { p.game.leftovers() }, [""; 0], "case {case}");
        assert_eq!(p.game.contacts.is_empty(), case >= 2, "case {case}: the contact leaves with the mod");
        if case == 3 {
            assert_eq!((p.game.messages.len(), p.game.answers.len()), (0, 0), "the conversation leaves with the contact");
            // An icon is only removed by the script that made it, and there is one try: the others leave with the game.
            let script = p.game.frame % 2;
            assert!(p.standing() == 0 && p.game.icons.iter().all(|i| i.script != script), "{:?}", p.game.icons);
        }
        p.correct();
    }
}

#[test]
fn with_few_images_of_vise_the_screens_still_open() {
    for own in [0, 1, 3, 8] {
        let mut p = Session::new();
        p.game.other_images = 63 - own;
        p.seconds(1.0);
        p.g_mut().founded = true;
        p.go(STREET, 0);
        p.seconds(2.0);
        p.open_on_phone();
        p.choose(|a| *a == Act::Full(Screen::Places));
        p.seconds(2.0);
        // What does not fit never arrives: the wait is only for what does.
        for _ in 0..400 {
            if p.game.loose() > 0 || own == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            p.frames(1);
        }
        assert_eq!(p.m.screen(), Some(Screen::Places), "{own}");
        assert!(p.game.loose() <= own && (own == 0 || p.game.loose() > 0), "{own}: {}", p.game.loose());
        (0..3).for_each(|_| p.key(BOTTOM));
        p.key(BACK);
        assert_eq!(p.m.screen(), None);
        assert!(p.game.errors.is_empty() && p.game.worst_deliveries <= 1, "{:#?}", p.game.errors);
    }
}

#[test]
fn the_cost_of_a_full_house_stays_low() {
    let place = for_sale();
    let mut p = Session::working(place);
    for job in [Job::Guard, Job::Guard, Job::Make, Job::Make, Job::Gather, Job::Sell, Job::Idle, Job::Idle] {
        p.member(job, Some(3));
    }
    p.furnish(place);
    let g = p.g_mut();
    (g.stock.material, g.stock.goods, g.stock.guns) = (240, [80, 80, 80], [2; 12]);
    p.seconds(60.0);
    assert_eq!(p.standing(), 8, "{:#?}", p.game.log_text);
    p.game.heavy_calls.clear();
    let from = p.game.frame;
    p.seconds(20.0);
    let frames = (p.game.frame - from) as usize;
    let mut per_frame: HashMap<i32, usize> = HashMap::new();
    p.game.heavy_calls.iter().for_each(|c| *per_frame.entry(c.0).or_default() += 1);
    println!("heavy calls: {} in {frames} frames, {} at most in one", p.game.heavy_calls.len(), per_frame.values().max().unwrap_or(&0));
    assert!(p.game.heavy_calls.iter().filter(|c| c.1 == 0).count() <= 2, "memory reads while playing");
    assert!(per_frame.values().all(|n| *n <= 4), "{per_frame:?}");
    p.correct();
}

// Robberies --------------------------------------------------------------------------------------------------------

/// A store near the street: a round room of 12 m with the door to the south.
const STORE: V3 = [0.0, 30.0, 30.0];
const STORE_ROOM: i32 = 777;
const CLERKS: u32 = 0x6B06_18A6;
const SECURITY: u32 = 0xB85C_6736;
const POLICE: u32 = 0xA49E_591C;

impl Session {
    fn add_store(&mut self) {
        self.game.rooms.push((STORE_ROOM, 0x5709_E000_0000_0001, STORE, 12.0));
        self.game.sites = vec![[0x3ECB_FF06, 0x08F4_9701, 1]];
    }
    /// The player walks into the store with everyone who follows, and stops 6 m from who works there.
    fn enter_store(&mut self, guns: &[Option<u8>]) -> (Vec<u16>, u64) {
        self.add_store();
        let keys: Vec<u16> = guns.iter().map(|gun| self.member(Job::Guard, *gun)).collect();
        (0..guns.len()).for_each(|i| _ = self.g_mut().follow(i, true));
        self.go([0.0, 10.0, 30.0], 0);
        self.gather();
        let clerk = self.someone(CLERKS, [0.0, 36.0, 30.0]);
        self.walk([0.0, 18.0, 30.0], 1.5);
        self.game.interior = STORE_ROOM;
        self.walk([0.0, 30.0, 30.0], 1.5);
        self.gather();
        (keys, clerk)
    }
    fn someone(&mut self, side: u32, at: V3) -> u64 {
        let h = self.game.add_person(1234, at, 0.0, false);
        self.change(h, |x| x.side = side);
        h
    }
    fn change(&mut self, h: u64, how: impl Fn(&mut Person)) {
        self.game.people.iter_mut().filter(|x| x.id == h).for_each(how);
    }
    fn task(&self, key: u16) -> Task {
        self.body(key).unwrap().task
    }
    /// Who this one has the gun on, standing or on the way to a place with room.
    fn covers(&self, key: u16) -> Option<u64> {
        match self.task(key) {
            Task::Cover(h) | Task::CoverFrom(_, h) => Some(h),
            _ => None,
        }
    }
    /// The way the game has it: the player aims, the place is being robbed, and who works there puts the hands up.
    fn rob(&mut self, clerk: u64) {
        self.game.sites[0][2] = 2;
        self.change(clerk, |x| x.surrendered = true);
    }
    fn pile(&mut self, model: usize, at: V3) -> u64 {
        self.game.next += 1;
        let id = 5_000 + self.game.next;
        self.game.objects.push(Object {
            id, model: MONEY[model], pos: at, heading: 0.0, frozen: true, interior: STORE_ROOM, vanishes_at: i32::MAX, held_by: None, of_street: true, taken: false, moved_at: 0,
        });
        id
    }
    fn move_pile(&mut self, id: u64, by: V3) {
        self.game.objects.iter_mut().filter(|o| o.id == id).for_each(|o| (0..3).for_each(|i| o.pos[i] += by[i]));
    }
}

#[test]
fn whoever_goes_along_takes_part_in_a_robbery() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4), Some(7), None]);
    p.seconds(3.0);
    assert!(keys.iter().all(|k| p.body(*k).unwrap().grouped && p.task(*k) == Task::Still), "a customer like any other: {:#?}", p.game.log_text);
    let asked = p.game.asked_floor;
    p.rob(clerk);
    let (closed, open, close_by) = (p.pile(0, [1.0, 36.5, 30.0]), p.pile(1, [-1.0, 36.5, 30.0]), p.pile(2, [0.0, 34.5, 30.0]));
    p.seconds(12.0);
    // The two with a gun cover and watch the door, whoever they are; the third stays by the player.
    let covers = keys.iter().filter(|k| p.covers(**k) == Some(clerk)).count();
    let at_door: Vec<u16> = keys.iter().copied().filter(|k| distance(p.body(*k).unwrap().pos, [0.0, 19.5, 30.0]) < 2.5).collect();
    assert_eq!((covers, at_door.len()), (1, 1), "{:#?}", p.game.log_text);
    assert_eq!(p.game.asked_floor, asked, "a free spot costs too much to look for in the middle of this");
    // Whoever aims does not step aside, and the player has to get out by the same door.
    assert!(keys.iter().all(|k| p.body(*k).unwrap().lets_by));
    let guard = p.body(at_door[0]).unwrap();
    let to_the_door = guard.pos[0].atan2(18.0 - guard.pos[1]);
    assert!((guard.heading - to_the_door).cos() > 0.9 && guard.pos[0].abs() > 0.5, "looks at the way out, and not in it: {} {to_the_door} {:?}", guard.heading, guard.pos);
    // Once there they stay: the group of the game does not take them back to the player.
    let at = guard.pos;
    for _ in 0..12 {
        p.seconds(1.0);
        assert!(distance(p.body(at_door[0]).unwrap().pos, at) < 0.3, "{:?}", p.body(at_door[0]).unwrap().pos);
    }
    assert!(p.body(keys[2]).unwrap().grouped && p.covers(keys[2]) != Some(clerk));
    // The player fires at who has the hands up: nobody else does.
    (p.game.aimed, p.game.player_shoots) = (Some(clerk), true);
    p.seconds(3.0);
    (p.game.aimed, p.game.player_shoots) = (None, false);
    assert!(keys.iter().all(|k| !matches!(p.task(*k), Task::Fight(_))));
    // Two drawers open: the money next to the player is theirs, and the closed one stays closed.
    let cash = p.g().cash;
    p.game.player = Some([0.0, 32.0, 30.0]);
    p.move_pile(open, [0.0, 0.0, 0.3]);
    p.move_pile(close_by, [0.0, 0.0, 0.3]);
    p.seconds(3.0);
    assert_eq!((p.g().cash, p.log_text("goes for the money")), (cash, 0), "the player still has time to take it");
    p.seconds(9.0);
    let left = |p: &Session, id: u64| p.game.objects.iter().any(|o| o.id == id);
    assert_eq!((left(&p, closed), left(&p, open), left(&p, close_by)), (true, false, true), "{:#?}", p.game.log_text);
    let got = p.g().cash - cash;
    assert!((40..=300).contains(&got), "{got}");
    // Out of there: everyone comes along, and the group hears of the money. The game takes a while to see it.
    p.walk([0.0, 18.0, 30.0], 3.0);
    p.game.interior = 0;
    p.seconds(1.5);
    p.game.sites[0][2] = 3;
    p.walk([0.0, 0.0, 30.0], 3.0);
    assert!(keys.iter().all(|k| p.body(*k).unwrap().lets_by), "the way out is when it matters");
    p.gather();
    p.seconds(14.0);
    assert!(keys.iter().all(|k| !p.body(*k).unwrap().lets_by), "{:#?}", p.game.log_text);
    // What the player walked away from is for the gang too, and the news has all of it.
    let got = p.g().cash - cash;
    assert_eq!((p.log_text("picked up"), p.log_text(&format!("Haul({got})"))), (2, 1), "{:#?}", p.game.log_text);
    assert_eq!((p.log_text("is being robbed"), p.log_text("is over after")), (1, 1), "{:#?}", p.game.log_text);
    p.game.objects.clear();
    p.correct();
}

#[test]
fn whoever_goes_along_answers_the_guards_and_the_police() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4), Some(7), None]);
    let guard = p.someone(SECURITY, [6.0, 32.0, 30.0]);
    p.rob(clerk);
    p.seconds(4.0);
    assert!(keys.iter().any(|k| p.covers(*k) == Some(guard)), "a guard is covered before anyone: {:#?}", p.game.log_text);
    // The guard fires.
    p.change(guard, |x| x.task = Task::Fight(PLAYER));
    p.seconds(2.5);
    assert_eq!((p.task(keys[0]), p.task(keys[1])), (Task::Fight(guard), Task::Fight(guard)), "{:#?}", p.game.log_text);
    assert!(!matches!(p.task(keys[2]), Task::Fight(_)), "with no gun, by the player");
    // Down, and the others go back to their parts, though the police is already coming in.
    p.change(guard, |x| x.health = 0);
    p.game.sites[0][2] = 5;
    p.seconds(8.0);
    assert_eq!(p.log_text("is over after"), 0);
    assert!(keys.iter().any(|k| p.covers(*k) == Some(clerk)), "{:#?}", p.game.log_text);
    // The police outside.
    p.game.wanted = true;
    p.game.sites[0][2] = 4;
    let cop = p.someone(POLICE, [4.0, 8.0, 30.0]);
    p.change(cop, |x| (x.task, x.holds_fire) = (Task::Fight(PLAYER), true));
    // The shots of before no longer count.
    p.seconds(25.0);
    assert!(keys.iter().all(|k| p.task(*k) != Task::Fight(cop)), "nobody of the gang fires first: {:#?}", p.game.log_text);
    p.change(cop, |x| x.holds_fire = false);
    p.seconds(2.5);
    assert_eq!((p.task(keys[0]), p.task(keys[1])), (Task::Fight(cop), Task::Fight(cop)), "{:#?}", p.game.log_text);
    p.change(cop, |x| x.health = 0);
    // On the way out it still counts, until the police lets go of them.
    p.walk([0.0, 18.0, 30.0], 3.0);
    p.game.interior = 0;
    p.walk([0.0, -10.0, 30.0], 3.0);
    p.seconds(30.0);
    let other = p.someone(POLICE, [4.0, -20.0, 30.0]);
    p.change(other, |x| x.task = Task::Fight(PLAYER));
    p.seconds(2.5);
    assert_eq!(p.task(keys[0]), Task::Fight(other), "{:#?}", p.game.log_text);
    // Over: an officer who goes on with their life is left alone, and one who fires at the player is not.
    p.change(other, |x| (x.task, x.health) = (Task::Still, 100_000));
    p.game.wanted = false;
    p.seconds(30.0);
    assert!(keys.iter().all(|k| p.task(*k) != Task::Fight(other)), "{:#?}", p.game.log_text);
    p.change(other, |x| x.task = Task::Fight(PLAYER));
    p.seconds(3.0);
    assert_eq!(p.task(keys[0]), Task::Fight(other), "{:#?}", p.game.log_text);
    assert!(p.game.wanted || p.game.called_off == 0, "the gang does not call off the police of a robbery");
    p.correct();
}

/// In the jewelry store tried in the game the guard fired at nobody: they walked up to the player and arrested them, with
/// three people of the gang just aiming. And in the street the police aimed at the player and told them to give up, with
/// everyone just watching. Unless it is the player who gives up.
#[test]
fn nobody_lets_the_player_be_arrested_unless_they_give_up() {
    for (gives_up, side, inside) in [(false, SECURITY, true), (false, POLICE, true), (false, POLICE, false), (true, SECURITY, true), (true, POLICE, false)] {
        let what = format!("gives up {gives_up}, {side:X}, in a robbery {inside}");
        let mut p = Session::working(for_sale());
        let (keys, clerk) = p.enter_store(&[Some(4), Some(7)]);
        if inside {
            p.rob(clerk);
        } else {
            p.game.sites.clear();
            p.walk([0.0, 18.0, 30.0], 3.0);
            p.game.interior = 0;
            p.walk([0.0, -30.0, 30.0], 3.0);
            p.gather();
        }
        p.game.wanted = side == POLICE;
        let me = p.game.player.unwrap();
        // Comes after the player, without aiming or saying anything yet: nobody of the gang begins it.
        let officer = p.someone(side, [me[0] + 14.0, me[1], me[2]]);
        p.change(officer, |x| (x.task, x.holds_fire, x.up_at, x.guns) = (Task::Fight(PLAYER), true, i32::MAX, vec![1]));
        p.change(officer, |x| x.pos[0] = me[0] + 13.0);
        p.seconds(2.0);
        let fights = |p: &Session| keys.iter().filter(|k| p.task(**k) == Task::Fight(officer)).count();
        assert_eq!(fights(&p), 0, "{what}: {:#?}", p.game.log_text);
        // A tap is the button to take cover, and not to give up.
        p.game.gives_up = true;
        p.seconds(if gives_up { 0.8 } else { 0.2 });
        p.game.gives_up = false;
        // From where they are, they tell the player to give up.
        p.change(officer, |x| x.arrests = true);
        p.seconds(2.5);
        assert_eq!(fights(&p), if gives_up { 0 } else { 2 }, "{what}: {:#?}", p.game.log_text);
        assert_eq!(p.log_text("someone tells the player to give up, and the gang answers"), !gives_up as usize, "{what}");
        // Whoever fires is answered all the same.
        p.change(officer, |x| x.holds_fire = false);
        p.seconds(2.5);
        assert_eq!(fights(&p), 2, "{what}: {:#?}", p.game.log_text);
        // Down, and everyone comes along again.
        p.change(officer, |x| x.health = 0);
        p.game.wanted = false;
        p.seconds(25.0);
        assert!(keys.iter().all(|k| !matches!(p.task(*k), Task::Fight(_))), "{what}: {:#?}", p.game.log_text);
        p.correct();
    }
}

/// The police aims at the player in the street, without a word.
#[test]
fn an_officer_who_aims_is_answered_and_so_are_the_ones_who_come_after() {
    let mut p = Session::working(for_sale());
    let key = p.member(Job::Guard, Some(4));
    p.g_mut().follow(0, true);
    p.go(STREET, 0);
    p.gather();
    let cop = |p: &mut Session, x: f32, aims: bool| {
        let h = p.someone(POLICE, [x, 0.0, 30.0]);
        p.change(h, |x| (x.task, x.holds_fire, x.aims, x.health, x.guns) = (Task::Fight(PLAYER), true, aims, 100_000, vec![1]));
        h
    };
    // An officer on their beat is nobody's business.
    let passer = p.someone(POLICE, [6.0, 6.0, 30.0]);
    p.seconds(3.0);
    assert!(!matches!(p.task(key), Task::Fight(_)));
    p.game.wanted = true;
    let first = cop(&mut p, 20.0, true);
    p.seconds(2.0);
    assert_eq!(p.task(key), Task::Fight(first), "{:#?}", p.game.log_text);
    assert_eq!(p.log_text("1 of the police: someone aims, and the gang answers"), 1);
    // Down. The next one only comes after the player, but from here on it is the same fight.
    p.change(first, |x| x.health = 0);
    p.seconds(14.0);
    let second = cop(&mut p, 24.0, false);
    p.seconds(2.0);
    assert_eq!(p.task(key), Task::Fight(second), "{:#?}", p.game.log_text);
    // The police lets go of them: it is over.
    p.change(second, |x| x.health = 0);
    p.game.wanted = false;
    p.seconds(14.0);
    let third = cop(&mut p, 24.0, false);
    p.change(third, |x| x.up_at = i32::MAX);
    p.seconds(1.0);
    assert_ne!(p.task(key), Task::Fight(third), "{:#?}", p.game.log_text);
    assert!(p.game.people.iter().any(|x| x.id == passer && x.health > 0));
    p.correct();
}

/// Neither a word nor a gun up: from this close nobody waits to see what they want.
#[test]
fn whoever_comes_after_the_player_is_answered_from_close() {
    let mut p = Session::working(for_sale());
    let key = p.member(Job::Guard, Some(4));
    p.g_mut().follow(0, true);
    p.go(STREET, 0);
    p.gather();
    let thug = p.someone(0x02B8_FA80, [14.0, 0.0, 30.0]);
    p.change(thug, |x| (x.task, x.holds_fire, x.health, x.guns) = (Task::Fight(PLAYER), true, 100_000, vec![1]));
    p.seconds(2.0);
    assert_ne!(p.task(key), Task::Fight(thug), "{:#?}", p.game.log_text);
    p.change(thug, |x| x.pos[0] = 4.0);
    p.seconds(2.0);
    assert_eq!((p.task(key), p.log_text("someone gets close, and the gang answers")), (Task::Fight(thug), 1), "{:#?}", p.game.log_text);
    p.change(thug, |x| x.health = 0);
    p.seconds(14.0);
    p.correct();
}

/// A customer reacted to the robbery and held the player, with everyone just watching.
#[test]
fn whoever_lays_hands_on_the_player_is_answered() {
    for (holds, armed) in [(true, false), (false, false), (true, true)] {
        let what = format!("holds {holds}, armed {armed}");
        let mut p = Session::working(for_sale());
        // One of them has no gun at all.
        let (keys, clerk) = p.enter_store(&[Some(4), None]);
        p.rob(clerk);
        p.seconds(3.0);
        let hero = p.someone(0x02B8_FA80, [1.0, 30.0, 30.0]);
        p.change(hero, |x| {
            (x.brawls, x.health) = (!holds, 100_000);
            x.guns = if armed { vec![1] } else { vec![] };
        });
        if holds {
            p.game.held_by = Some(hero);
        } else {
            p.change(hero, |x| (x.task, x.holds_fire) = (Task::Fight(PLAYER), true));
        }
        // Somebody else comes after the player too, and is closer to the one with the gun: the hands come first.
        let mut at = p.body(keys[0]).unwrap().pos;
        at[0] += 0.6;
        let other = p.someone(0x02B8_FA80, at);
        p.change(other, |x| (x.task, x.holds_fire, x.health, x.guns) = (Task::Fight(PLAYER), true, 100_000, vec![1]));
        p.seconds(2.0);
        assert_eq!(p.task(keys[0]), Task::Fight(hero), "{what}: {:#?}", p.game.log_text);
        // With the bare hands too, unless there is a gun on the other side.
        assert_eq!(p.task(keys[1]) == Task::Fight(hero), !armed, "{what}: {:#?}", p.game.log_text);
        // Down: both go back to their parts.
        [hero, other].iter().for_each(|h| p.change(*h, |x| x.health = 0));
        p.game.held_by = None;
        p.seconds(25.0);
        assert!(keys.iter().all(|k| !matches!(p.task(*k), Task::Fight(_))), "{what}: {:#?}", p.game.log_text);
        p.correct();
    }
}

/// In the getaway the police came after the car, and nobody in it fired; nor when the player got out.
#[test]
fn the_ones_in_the_car_fire_from_it_and_go_on_when_the_player_gets_out() {
    // The last one has nothing to fire with: nothing at all, or a bat.
    for bare in [None, Some(0)] {
        let mut p = Session::working(for_sale());
        let (keys, clerk) = p.enter_store(&[Some(4), Some(7), bare]);
        p.rob(clerk);
        p.seconds(3.0);
        p.walk([0.0, 18.0, 30.0], 3.0);
        (p.game.interior, p.game.sites[0][2], p.game.wanted) = (0, 3, true);
        p.walk([0.0, 5.0, 30.0], 3.0);
        let car = p.drive();
        p.seconds(12.0);
        let rides = |p: &Session| keys.iter().filter(|k| p.body(**k).unwrap().seat.is_some_and(|s| s.0 == car)).count();
        assert_eq!(rides(&p), 3, "{:#?}", p.game.log_text);
        // The police comes after them, in a vehicle: they do not even aim.
        let cop = p.someone(POLICE, [12.0, 0.0, 30.0]);
        p.change(cop, |x| (x.task, x.holds_fire, x.health, x.whole, x.guns) = (Task::Fight(PLAYER), true, 100_000, 100_000, vec![1]));
        p.game.damage[1] = 7;
        p.seconds(4.0);
        assert_eq!((p.task(keys[0]), p.task(keys[1])), (Task::Fight(cop), Task::Fight(cop)), "{:#?}", p.game.log_text);
        assert_eq!(rides(&p), 3, "from the seat: {:#?}", p.game.log_text);
        let health = |p: &Session| p.game.people.iter().find(|x| x.id == cop).unwrap().health;
        assert!(health(&p) < 100_000 && !matches!(p.task(keys[2]), Task::Fight(_)), "the one with no gun stays put");
        // A long way with the police behind: nobody gets out, and nobody stops.
        p.walk([0.0, -60.0, 30.0], 12.0);
        p.change(cop, |x| x.pos = [10.0, -60.0, 30.0]);
        p.seconds(3.0);
        assert_eq!((rides(&p), p.task(keys[0])), (3, Task::Fight(cop)), "{:#?}", p.game.log_text);
        // The player gets out: so do they, and the fight goes on.
        p.get_out();
        p.seconds(6.0);
        assert_eq!((rides(&p), p.task(keys[0]), p.task(keys[1])), (0, Task::Fight(cop), Task::Fight(cop)), "{:#?}", p.game.log_text);
        assert!(keys.iter().all(|k| p.body(*k).unwrap().leaves_car), "as everyone does, once out of it");
        let before = health(&p);
        p.seconds(2.0);
        assert!(health(&p) < before);
        // Back in the car with the same one behind them, and it never stops.
        p.game.player_car = Some(car);
        p.game.vehicles.iter_mut().filter(|v| v.id == car).for_each(|v| v.driver = Some(PLAYER));
        (0..60).for_each(|_| if rides(&p) < 3 { p.frames(6) });
        assert_eq!(rides(&p), 3, "{:#?}", p.game.log_text);
        p.change(cop, |x| x.pos = [8.0, -90.0, 30.0]);
        p.walk([0.0, -100.0, 30.0], 10.0);
        assert_eq!((rides(&p), p.task(keys[0]), p.task(keys[1])), (3, Task::Fight(cop), Task::Fight(cop)), "{:#?}", p.game.log_text);
        // And after it they are with the player again.
        p.change(cop, |x| x.health = 0);
        p.game.wanted = false;
        p.seconds(30.0);
        p.gather();
        p.correct();
    }
}

/// Four of the crew and an ordinary car, which takes three.
fn four_with_the_player() -> (Session, Vec<u16>) {
    let mut p = Session::at(for_sale());
    let keys: Vec<u16> = [Some(4), Some(7), Some(4), Some(7)].map(|gun| p.member(Job::Guard, gun)).into();
    (0..4).for_each(|i| _ = p.g_mut().follow(i, true));
    p.go(STREET, 0);
    p.gather();
    p.game.roads = vec![(STREET, 2000.0)];
    (p, keys)
}
fn parked(p: &mut Session, n: u64, at: V3) -> u64 {
    let id = 2 * PEOPLE + 700_000 + n;
    p.game.vehicles.push(Vehicle { id, model: 6, pos: at, health: 1000, driver: None, drives: false, after: None, class: 1, lock: 1, lights: false, stolen: true, owned: false, awake: true });
    id
}

/// Seen in the game: the fourth got in the full car by the group of the game, in the place of another, who got in again in the
/// place of the first. It went on until the player got out.
#[test]
fn nobody_takes_the_seat_of_another() {
    let (mut p, keys) = four_with_the_player();
    let car = p.drive();
    p.seconds(12.0);
    let seats = |p: &Session| keys.iter().map(|k| p.body(*k).unwrap().seat).collect::<Vec<_>>();
    let first = seats(&p);
    assert_eq!(first.iter().filter(|s| s.is_some_and(|s| s.0 == car)).count(), 3, "{:#?}", p.game.log_text);
    for _ in 0..40 {
        p.seconds(0.5);
        assert_eq!(seats(&p), first, "{:#?}", p.game.log_text);
    }
    // The one who is left stays next to the car and, on foot, is in the group again.
    let out = keys[first.iter().position(Option::is_none).unwrap()];
    assert!(distance(p.body(out).unwrap().pos, p.game.player.unwrap()) < 12.0);
    assert!(!p.body(out).unwrap().grouped, "the group would put them in the car");
    p.get_out();
    p.seconds(4.0);
    p.gather();
    assert!(keys.iter().all(|k| p.body(*k).unwrap().grouped), "{:#?}", p.game.log_text);
    p.correct();
}

/// Seen in the game: whoever was on the left of the car and had the seat next to the player opened the door of the driver,
/// pulled the player out, sat at the wheel and moved over.
#[test]
fn nobody_pulls_the_player_out_of_the_car() {
    for turn in [0.0, 2.0, -1.2, 3.1] {
        let mut p = Session::at(for_sale());
        let key = p.member(Job::Guard, None);
        p.g_mut().follow(0, true);
        p.go(STREET, 0);
        p.gather();
        p.game.car_turn = turn;
        let (sin, cos) = turn.sin_cos();
        let here = p.game.player.unwrap();
        // Right in front of the door of the driver, and then coming from far away.
        for away in [1.7, 5.0, 20.0] {
            let id = p.body(key).unwrap().id;
            p.change(id, |x| x.pos = [here[0] - cos * away, here[1] - sin * away, here[2]]);
            let car = p.drive();
            p.seconds(if away < 10.0 { 7.0 } else { 12.0 });
            assert_eq!(p.body(key).unwrap().seat, Some((car, 0)), "{turn} {away} {:#?}", p.game.log_text);
            assert_eq!(p.game.player_car, Some(car));
            p.correct();
            p.get_out();
            p.seconds(4.0);
            p.gather();
        }
    }
}

/// With a wall against the doors of one side they go in through the other one, or in another car: nobody stays in the street,
/// and nobody pulls anybody out.
#[test]
fn a_wall_against_the_doors_leaves_nobody_in_the_street() {
    // In front of the player nobody shows up in a seat out of nowhere.
    for (heading, in_view) in [(std::f32::consts::FRAC_PI_2, true), (-std::f32::consts::FRAC_PI_2, false)] {
        let (mut p, keys) = four_with_the_player();
        let here = p.game.player.unwrap();
        let other = parked(&mut p, 1, [here[0] - 9.0, here[1] + 9.0, here[2]]);
        p.game.heading = heading;
        for (i, k) in keys.iter().enumerate() {
            let id = p.body(*k).unwrap().id;
            let at = [here[0] - 3.5, here[1] + i as f32 * 1.5 - 3.0, here[2]];
            p.change(id, |x| x.pos = at);
            assert_eq!(p.game.in_view(at), in_view);
        }
        let car = p.drive();
        p.game.leaning = vec![(car, 1.0)];
        let sit = |p: &Session| {
            let driver = p.game.vehicles.iter().find(|v| v.id == other).unwrap().driver;
            keys.iter().filter(|k| p.body(**k).is_some_and(|x| x.seat.is_some() || driver == Some(x.id))).count()
        };
        let mut took = 0.0;
        while sit(&p) < 4 && took < 90.0 {
            p.seconds(0.5);
            took += 0.5;
        }
        assert!(took < 40.0, "{in_view}: {took} s, {} sit {:#?}", sit(&p), p.game.log_text);
        let next_to_the_player = keys.iter().any(|k| p.body(*k).unwrap().seat == Some((car, 0)));
        assert_eq!(next_to_the_player, !in_view, "{:#?}", p.game.log_text);
        assert_eq!(p.game.player_car, Some(car));
        p.correct();
    }
}

/// Seen in the game: two of them gave up their seat because another one was passing by it, on the way to the seat beyond.
#[test]
fn who_passes_by_a_seat_does_not_take_it() {
    for (stays, gives_up) in [(1.5, false), (6.0, true)] {
        let mut p = Session::at(for_sale());
        let key = p.member(Job::Guard, None);
        p.g_mut().follow(0, true);
        p.go(STREET, 0);
        p.gather();
        let here = p.game.player.unwrap();
        let id = p.body(key).unwrap().id;
        p.change(id, |x| x.pos = [here[0] + 22.0, here[1], here[2]]);
        let car = p.drive();
        let before = p.log_text("comes running");
        (0..60).for_each(|_| if p.log_text("goes to the vehicle") == 0 { p.frames(3) });
        let other = p.game.add_person(1234, here, 0.0, false);
        p.change(other, |x| x.seat = Some((car, 0)));
        p.seconds(stays);
        p.game.take_away(other);
        p.seconds(12.0);
        assert_eq!(p.log_text("comes running") > before, gives_up, "{:#?}", p.game.log_text);
        assert!(p.body(key).unwrap().seat.is_some_and(|s| s.0 == car), "{:#?}", p.game.log_text);
        p.correct();
    }
}

/// The seat next to the player first, and then the one behind on the side each one is on.
#[test]
fn each_one_takes_the_door_of_their_side() {
    for side in [1.0, -1.0] {
        let (mut p, keys) = four_with_the_player();
        let here = p.game.player.unwrap();
        for (i, k) in keys.iter().enumerate() {
            let id = p.body(*k).unwrap().id;
            // The first one next to the door, and one on each side; the last one is far away.
            let x = [2.0, 3.0 * side, -3.0 * side, 24.0][i];
            p.change(id, |a| a.pos = [here[0] + x, here[1], here[2]]);
        }
        let car = p.drive();
        p.seconds(8.0);
        let seat = |k: u16| p.body(k).unwrap().seat;
        let right = if side > 0.0 { keys[1] } else { keys[2] };
        let left = if side > 0.0 { keys[2] } else { keys[1] };
        assert_eq!((seat(keys[0]), seat(right), seat(left)), (Some((car, 0)), Some((car, 2)), Some((car, 1))), "{side} {:#?}", p.game.log_text);
        p.correct();
    }
}

/// Who has no seat takes a car parked around there and goes after the player.
#[test]
fn whoever_does_not_fit_comes_in_another_car() {
    let (mut p, keys) = four_with_the_player();
    let here = p.game.player.unwrap();
    // The closest ones do not do: somebody at the wheel, locked, of the police, a motorcycle, a wreck and somebody waiting in
    // the seat next to the wheel.
    let at = |x: f32| [here[0] + x, here[1] + 9.0, here[2]];
    let not: Vec<u64> = (0..6).map(|i| parked(&mut p, i, at(i as f32 * 2.0))).collect();
    let owner = p.game.add_person(1234, at(0.0), 0.0, false);
    for v in p.game.vehicles.iter_mut() {
        match not.iter().position(|n| *n == v.id) {
            Some(0) => v.driver = Some(owner),
            Some(1) => v.lock = 7,
            Some(2) => v.lights = true,
            Some(3) => v.class = 8,
            Some(4) => v.health = 0,
            _ => {}
        }
    }
    let waits = p.game.add_person(1234, at(10.0), 0.0, false);
    p.change(waits, |x| x.seat = Some((not[5], 0)));
    let good = parked(&mut p, 9, at(14.0));
    let car = p.drive();
    p.seconds(15.0);
    let id = |p: &Session, k: u16| p.body(k).unwrap().id;
    let wheel = |p: &Session| p.game.vehicles.iter().find(|v| v.id == good).and_then(|v| v.driver);
    let driver = keys.iter().copied().find(|k| Some(id(&p, *k)) == wheel(&p)).unwrap_or_else(|| panic!("{:#?}", p.game.log_text));
    assert_eq!(keys.iter().filter(|k| p.body(**k).unwrap().seat.is_some_and(|s| s.0 == car)).count(), 3);
    assert_eq!(p.log_text("goes to another vehicle"), 1, "straight to the one that does: {:#?}", p.game.log_text);
    // Two kilometers, faster than anyone runs: always close behind.
    for i in 1..=8 {
        p.walk([here[0], here[1] - 250.0 * i as f32, here[2]], 25.0);
        let v = p.game.vehicles.iter().find(|v| v.id == good).unwrap();
        assert!(v.driver == Some(id(&p, driver)) && distance(v.pos, p.game.player.unwrap()) < 40.0, "{i}: {v:?} {:#?}", p.game.log_text);
    }
    // Held up by the traffic, a long way behind and out of sight: they still get there.
    let me = p.game.player.unwrap();
    let far = [250.0, -250.0].map(|y| [me[0], me[1] + y, me[2]]).into_iter().find(|q| !p.game.in_view(*q)).unwrap();
    p.game.vehicles.iter_mut().filter(|v| v.id == good).for_each(|v| v.pos = far);
    p.seconds(15.0);
    assert_eq!((p.log_text("was left"), wheel(&p)), (0, Some(id(&p, driver))));
    // There they leave both cars and are together again.
    p.get_out();
    p.seconds(8.0);
    p.gather();
    assert!(wheel(&p).is_none() && keys.iter().all(|k| p.body(*k).unwrap().grouped), "{:#?}", p.game.log_text);
    assert!(p.game.vehicles.iter().filter(|v| not.contains(&v.id)).all(|v| v.driver.is_none_or(|d| d == owner)));
    p.correct();
}

/// A car with one seat besides the wheel: the three who are left go in the same one, and nobody is left behind.
#[test]
fn the_ones_who_do_not_fit_go_together() {
    let (mut p, keys) = four_with_the_player();
    let here = p.game.player.unwrap();
    let other = parked(&mut p, 1, [here[0] + 9.0, here[1] + 9.0, here[2]]);
    parked(&mut p, 2, [here[0] + 14.0, here[1] + 9.0, here[2]]);
    let car = p.drive();
    // Two of the three seats have somebody of the street in them.
    for s in [1, 2] {
        let id = p.game.add_person(1234, here, 0.0, false);
        p.change(id, |x| x.seat = Some((car, s)));
    }
    p.seconds(20.0);
    let v = |p: &Session| p.game.vehicles.iter().find(|v| v.id == other).unwrap().clone();
    let with = |p: &Session| keys.iter().filter(|k| p.body(**k).is_some_and(|x| x.seat.is_some_and(|s| s.0 == other))).count();
    assert!(v(&p).driver.is_some() && with(&p) == 2, "{:?} {:#?}", v(&p), p.game.log_text);
    p.walk([here[0], here[1] - 400.0, here[2]], 25.0);
    assert!(with(&p) == 2 && distance(v(&p).pos, p.game.player.unwrap()) < 40.0);
    // The police comes after them: who is not at the wheel fires, and the car goes on.
    let at = p.game.player.unwrap();
    let cop = p.someone(POLICE, [at[0] + 12.0, at[1], at[2]]);
    p.change(cop, |x| (x.task, x.holds_fire, x.aims, x.health, x.whole, x.guns) = (Task::Fight(PLAYER), true, true, 100_000, 100_000, vec![1]));
    p.game.wanted = true;
    p.seconds(4.0);
    let fire = |p: &Session| keys.iter().filter(|k| p.task(**k) == Task::Fight(cop)).count();
    assert_eq!((fire(&p), with(&p)), (3, 2), "{:#?}", p.game.log_text);
    p.walk([at[0], at[1] - 300.0, at[2]], 25.0);
    assert!(v(&p).driver.is_some() && distance(v(&p).pos, p.game.player.unwrap()) < 40.0, "{:#?}", p.game.log_text);
    // The one at the wheel is gone: another one takes it.
    p.change(cop, |x| x.health = 0);
    p.game.wanted = false;
    p.seconds(4.0);
    let driver = v(&p).driver.unwrap();
    p.game.take_away(driver);
    p.seconds(20.0);
    assert!(v(&p).driver.is_some_and(|d| d != driver) && with(&p) == 1, "{:?} {:#?}", v(&p), p.game.log_text);
    p.correct();
}

/// Whoever is at the wheel of the other car does not leave the slowest one in the street.
#[test]
fn the_other_car_waits_for_everyone() {
    let (mut p, keys) = four_with_the_player();
    let here = p.game.player.unwrap();
    let other = parked(&mut p, 1, [here[0] + 9.0, here[1] + 9.0, here[2]]);
    let car = p.drive();
    for s in [1, 2] {
        let id = p.game.add_person(1234, here, 0.0, false);
        p.change(id, |x| x.seat = Some((car, s)));
    }
    (0..200).for_each(|_| if p.log_text("goes to another vehicle") < 3 { p.frames(3) });
    let v = |p: &Session| p.game.vehicles.iter().find(|v| v.id == other).unwrap().clone();
    let with = |p: &Session| keys.iter().filter(|k| p.body(**k).is_some_and(|x| x.seat.is_some_and(|s| s.0 == other))).count();
    // The last one to know is held up around the corner.
    let slow = keys.iter().rev().map(|k| p.body(*k).unwrap()).find(|x| x.seat.is_none()).unwrap().id;
    p.change(slow, |x| x.pos = [here[0] + 9.0, here[1] + 38.0, here[2]]);
    (0..200).for_each(|_| if v(&p).driver.is_none() { p.frames(3) });
    let at = v(&p);
    assert!(at.driver.is_some_and(|d| d != slow) && with(&p) < 2, "{:#?}", p.game.log_text);
    p.walk([here[0], here[1] - 60.0, here[2]], 25.0);
    assert!(with(&p) < 2 && distance(v(&p).pos, at.pos) < 1.0, "{:?} {:#?}", v(&p), p.game.log_text);
    p.seconds(16.0);
    assert!(with(&p) == 2 && distance(v(&p).pos, p.game.player.unwrap()) < 40.0, "{} {:?} {:#?}", with(&p), v(&p), p.game.log_text);
    p.correct();
}

/// Nobody takes another car for a boat, or when the player only sat for a moment.
#[test]
fn another_car_is_only_taken_for_the_road() {
    for class in [14, 15, 16] {
        let (mut p, _) = four_with_the_player();
        let here = p.game.player.unwrap();
        let other = parked(&mut p, 1, [here[0] + 9.0, here[1] + 9.0, here[2]]);
        let car = p.drive();
        p.game.vehicles.iter_mut().filter(|v| v.id == car).for_each(|v| v.class = class);
        p.seconds(15.0);
        assert!(p.game.vehicles.iter().find(|v| v.id == other).unwrap().driver.is_none(), "{class}: {:#?}", p.game.log_text);
        p.correct();
    }
}

/// Seen in the game: two of them ran in circles for minutes, always 70 m away.
#[test]
fn whoever_runs_in_circles_starts_again_closer() {
    let mut p = Session::at(for_sale());
    let key = p.member(Job::Guard, None);
    p.g_mut().follow(0, true);
    p.go(STREET, 0);
    p.gather();
    let here = p.game.player.unwrap();
    // On the other side of something: they walk all the time and never get closer.
    p.game.group_walks = false;
    let id = p.body(key).unwrap().id;
    let mut away = 0.0;
    for i in 0..400 {
        let a = i as f32 * 0.3;
        if p.log_text("could not come") == 0 {
            p.change(id, |x| x.pos = [here[0] + 90.0 + a.cos() * 6.0, here[1] + a.sin() * 6.0, here[2]]);
        }
        p.frames(3);
        away = distance(p.body(key).unwrap().pos, here);
    }
    assert!(p.log_text("could not come") >= 1, "{away} {:#?}", p.game.log_text);
    p.correct();
}

/// An ordinary car takes three, and the game offers its outside to whoever is left: they fell at the first post.
#[test]
fn whoever_does_not_fit_in_the_car_fights_on_foot() {
    [false, true].into_iter().for_each(does_not_fit);
}

fn does_not_fit(again: bool) {
    let mut p = Session::at(for_sale());
    let keys: Vec<u16> = [Some(4), Some(7), Some(4), Some(7)].map(|gun| p.member(Job::Guard, gun)).into();
    (0..4).for_each(|i| _ = p.g_mut().follow(i, true));
    p.go(STREET, 0);
    p.gather();
    let car = p.drive();
    p.seconds(12.0);
    let left = |p: &Session| -> Vec<u16> { keys.iter().copied().filter(|k| p.body(*k).is_some_and(|x| x.seat.is_none())).collect() };
    assert_eq!(left(&p).len(), 1, "{:#?}", p.game.log_text);
    let out = left(&p)[0];
    // The police comes with the car stopped: that one answers next to it, and the others from inside.
    let here = p.game.player.unwrap();
    let cop = p.someone(POLICE, [here[0] + 12.0, here[1], 30.0]);
    p.change(cop, |x| (x.task, x.holds_fire, x.aims, x.health, x.whole, x.guns) = (Task::Fight(PLAYER), true, true, 100_000, 100_000, vec![1]));
    p.game.wanted = true;
    for _ in 0..6 {
        p.seconds(2.0);
        assert!(keys.iter().all(|k| p.task(*k) == Task::Fight(cop)), "{:#?}", p.game.log_text);
        assert_eq!(left(&p), [out], "nobody else gets out");
    }
    let gone = keys.iter().position(|k| *k != out).unwrap();
    let back_in = |p: &mut Session| {
        p.game.player_car = Some(car);
        p.game.vehicles.iter_mut().filter(|v| v.id == car).for_each(|v| v.driver = Some(PLAYER));
    };
    if again {
        // Out and in again in the middle of it, with one less: now there is a seat.
        p.get_out();
        p.g_mut().follow(gone, false);
        p.seconds(6.0);
        back_in(&mut p);
        p.seconds(20.0);
        assert!(p.body(out).unwrap().seat.is_some(), "{:#?}", p.game.log_text);
        return p.correct();
    }
    // The car goes: they do not stay fighting for a player who is far away.
    p.walk([here[0], here[1] - 200.0, 30.0], 20.0);
    p.seconds(2.0);
    assert!(p.body(out).is_none_or(|x| !matches!(x.task, Task::Fight(_))), "{:#?}", p.game.log_text);
    // There is a seat for them the next time, if somebody is gone.
    p.get_out();
    p.change(cop, |x| x.health = 0);
    p.game.wanted = false;
    p.seconds(30.0);
    p.gather();
    p.g_mut().follow(gone, false);
    p.seconds(2.0);
    back_in(&mut p);
    p.seconds(15.0);
    assert!(p.body(out).unwrap().seat.is_some(), "{:#?}", p.game.log_text);
    p.correct();
}

/// They were on top of each other, and of the player.
#[test]
fn nobody_stays_on_top_of_the_player_or_of_the_others() {
    let mut p = Session::working(for_sale());
    let keys: Vec<u16> = [Some(4), Some(7), None, Some(4)].map(|gun| p.member(Job::Guard, gun)).into();
    (0..4).for_each(|i| _ = p.g_mut().follow(i, true));
    p.go(STREET, 0);
    p.gather();
    // As the group of the game leaves them.
    for (i, k) in keys.iter().enumerate() {
        let h = p.m.cast().get(Who::Member(*k)).unwrap().h[0];
        p.change(h, |x| x.pos = [0.5 - i as f32 * 0.3, 0.4 + i as f32 * 0.2, 30.0]);
    }
    p.seconds(9.0);
    let at = |p: &Session| -> Vec<V3> { keys.iter().map(|k| p.body(*k).unwrap().pos).collect() };
    let q = at(&p);
    assert!(q.iter().all(|x| distance(*x, STREET) > 1.9), "{q:?} {:#?}", p.game.log_text);
    assert!((0..4).all(|i| (0..i).all(|j| distance(q[i], q[j]) > 1.0)), "{q:?} {:#?}", p.game.log_text);
    // Once there they stay, and come along as soon as the player goes on.
    p.seconds(10.0);
    assert!(at(&p).iter().zip(&q).all(|(a, b)| distance(*a, *b) < 0.3), "{:?} {q:?}", at(&p));
    p.walk([0.0, 30.0, 30.0], 2.0);
    p.seconds(3.0);
    assert!(at(&p).iter().all(|x| distance(*x, [0.0, 30.0, 30.0]) < 6.0) && keys.iter().all(|k| p.body(*k).unwrap().grouped), "{:?} {:#?}", at(&p), p.game.log_text);
    // With walls all around there is nowhere to go: they stay with the player.
    p.game.walls = (0..12).map(|i| ([(i as f32 * 0.52).sin() * 1.4, 30.0 + (i as f32 * 0.52).cos() * 1.4, 30.0], 0.6)).collect();
    for (i, k) in keys.iter().enumerate() {
        let h = p.m.cast().get(Who::Member(*k)).unwrap().h[0];
        p.change(h, |x| x.pos = [0.5 - i as f32 * 0.3, 30.4 + i as f32 * 0.2, 30.0]);
    }
    p.seconds(9.0);
    assert!(keys.iter().all(|k| p.task(*k) == Task::Still), "{:#?}", p.game.log_text);
    p.correct();
}

/// In the store everyone who aimed ended up a step from the player.
#[test]
fn whoever_aims_gives_the_player_room() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4), Some(7), Some(4)]);
    let customer = p.someone(0x02B8_FA80, [3.0, 33.0, 30.0]);
    p.change(customer, |x| x.surrendered = true);
    p.rob(clerk);
    let me = [0.0, 33.5, 30.0];
    p.walk(me, 1.5);
    p.seconds(12.0);
    let away = |p: &Session| -> Vec<f32> { keys.iter().map(|k| distance(p.body(*k).unwrap().pos, me)).collect() };
    let first = away(&p);
    assert!(first.iter().all(|d| *d > 2.0), "{first:?} {:#?}", p.game.log_text);
    assert!(keys.iter().any(|k| p.covers(*k) == Some(clerk)), "{:#?}", p.game.log_text);
    // And there they stay: nobody comes and goes.
    let lines = p.log_text("is on top of the player");
    p.seconds(20.0);
    assert!(away(&p).iter().zip(&first).all(|(a, b)| (a - b).abs() < 0.4), "{:?} {first:?} {:#?}", away(&p), p.game.log_text);
    assert_eq!((p.log_text("is on top of the player"), p.log_text("keeps ending up on top")), (lines, 0), "{:#?}", p.game.log_text);
    assert!(keys.iter().any(|k| p.covers(*k) == Some(clerk)), "{:#?}", p.game.log_text);
    p.correct();
}

/// The place with the most room around is right on top of the clerk; or from it a shelf hides who is covered; or it is behind
/// the player, and closer to the clerk they would be on top of them again.
#[test]
fn whoever_aims_goes_where_they_still_see_who_they_cover() {
    let (me, clerk_at) = ([0.0, 31.5, 30.0], [0.0, 36.0, 30.0]);
    for (hidden, open) in [(0.0, None), (1.0f32, Some([3, 9])), (-1.0, Some([3, 9])), (0.0, Some([0, 6]))] {
        let mut p = Session::working(for_sale());
        let (keys, clerk) = p.enter_store(&[Some(4), Some(7)]);
        if let Some(ways) = open {
            // Shelves around the player, with room to the left and to the right, or only behind.
            p.game.walls = (0..12).filter(|i| !ways.contains(i)).map(|i| (i as f32 * 0.5236).sin_cos()).map(|(s, c)| ([me[0] + s * 2.2, me[1] + c * 2.2, 30.0], 0.35)).collect();
        }
        if hidden != 0.0 {
            p.game.walls.push(([hidden * 3.65, 32.35, 30.0], 0.45));
        }
        p.walk(me, 1.5);
        p.rob(clerk);
        // Whoever goes to the door passes right there, and does not stay.
        for _ in 0..if open == Some([0, 6]) { 90 } else { 0 } {
            p.frames(1);
            if let Some(k) = keys.iter().find(|k| matches!(p.task(**k), Task::Walk(..) | Task::Straight(..))) {
                let h = p.m.cast().get(Who::Member(*k)).unwrap().h[0];
                p.change(h, |x| x.pos = [0.3, 27.0, 30.0]);
            }
        }
        p.seconds(16.0);
        let k = *keys.iter().find(|k| p.covers(**k) == Some(clerk)).unwrap_or_else(|| panic!("{hidden}: {:#?}", p.game.log_text));
        let q = p.body(k).unwrap().pos;
        assert!(distance(q, me) > 2.0 && distance(q, clerk_at) > 2.0 && q[0] * hidden <= 0.0, "{hidden}: {q:?} {:#?}", p.game.log_text);
        p.correct();
    }
}

/// Wherever they go, the player comes after them: they leave the clerk to somebody else and find something else to do.
#[test]
fn whoever_keeps_ending_up_on_top_of_the_player_does_something_else() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4)]);
    p.rob(clerk);
    p.walk([0.0, 33.5, 30.0], 1.5);
    p.seconds(10.0);
    for _ in 0..2 {
        let q = p.body(keys[0]).unwrap().pos;
        p.walk([q[0] + 0.3, q[1], q[2]], 2.0);
        p.seconds(12.0);
    }
    assert_eq!(p.log_text("keeps ending up on top of the player: does something else"), 1, "{:#?}", p.game.log_text);
    let me = p.game.player.unwrap();
    // Each one stops within half a meter of their place.
    assert!(p.covers(keys[0]).is_none() && distance(p.body(keys[0]).unwrap().pos, me) > 1.5, "{:#?}", p.game.log_text);
    p.correct();
}

/// Where the player walked there is floor; to the side of it there may be a wall or a shelf.
#[test]
fn whoever_watches_the_door_fits_where_they_stay() {
    for (walls, sides) in [(vec![], [1.1, -1.1]), (vec![-1.1], [-1.1, -1.1]), (vec![1.1], [1.1, 1.1]), (vec![1.1, -1.1], [0.0, 0.0])] {
        let mut p = Session::working(for_sale());
        p.game.walls = walls.iter().flat_map(|x| [20.0, 21.0].map(|y| ([*x, y, 30.0], 0.7))).collect();
        // Two people to cover, so that two are left for the door.
        let (keys, clerk) = p.enter_store(&[Some(4), Some(7), Some(4), Some(7)]);
        let customer = p.someone(0x02B8_FA80, [3.0, 33.0, 30.0]);
        p.change(customer, |x| x.surrendered = true);
        p.rob(clerk);
        p.seconds(12.0);
        let mut at: Vec<V3> = keys.iter().filter(|k| p.task(**k) == Task::Stand).map(|k| p.body(*k).unwrap().pos).collect();
        at.sort_by(|a, b| a[1].total_cmp(&b[1]));
        assert_eq!(at.len(), 2, "{:#?}", p.game.log_text);
        // The way in is to the north, so the first one's side, the left, is to the west.
        for (i, (q, side)) in at.iter().zip(sides).enumerate() {
            // The group of the game may take them a step to the player between the end of the turn and the next look.
            assert!((q[0] + side).abs() < 0.7 && (q[1] - 20.3 - i as f32).abs() < 1.3, "{walls:?} {i}: {q:?}");
        }
        // With nobody left to cover, whoever covered them has nothing to do at the door, where there is one in each place.
        [clerk, customer].into_iter().for_each(|h| p.change(h, |x| x.health = 0));
        p.seconds(12.0);
        let at: Vec<V3> = keys.iter().filter(|k| p.task(**k) == Task::Stand).map(|k| p.body(*k).unwrap().pos).collect();
        let apart = |i: usize| (0..i).all(|j| distance(at[i], at[j]) > 0.8);
        assert!(at.len() == 4 && (0..4).all(apart), "{at:?} {:#?}", p.game.log_text);
        assert_eq!(at.iter().filter(|q| q[1] < 23.0).count(), 2, "two at the door, and the others where there is room: {at:?}");
        p.correct();
    }
}

/// The clerk had a gun and is down: the one who was on them goes to the door too, and not to where the other one is.
#[test]
fn two_at_the_door_do_not_stay_in_the_same_place() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4), Some(7)]);
    p.rob(clerk);
    p.seconds(12.0);
    p.change(clerk, |x| x.health = 0);
    p.seconds(12.0);
    let at = [0, 1].map(|i| p.body(keys[i]).unwrap().pos);
    assert!(at.iter().all(|q| distance(*q, [0.0, 20.0, 30.0]) < 2.5) && distance(at[0], at[1]) > 0.8, "{at:?} {:#?}", p.game.log_text);
    p.correct();
}

/// Who works there opens the drawers and may have a gun: a customer comes after, even if closer.
#[test]
fn a_clerk_is_covered_before_a_customer() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4)]);
    let customer = p.someone(0x02B8_FA80, [1.0, 31.0, 30.0]);
    p.change(customer, |x| x.surrendered = true);
    p.rob(clerk);
    p.seconds(3.0);
    assert_eq!(p.covers(keys[0]), Some(clerk), "{:#?}", p.game.log_text);
    // A guard who comes in later is worth leaving the clerk for.
    let guard = p.someone(SECURITY, [6.0, 32.0, 30.0]);
    p.seconds(5.0);
    assert_eq!(p.covers(keys[0]), Some(guard), "{:#?}", p.game.log_text);
    p.correct();
}

/// In the first store tried in the game the clerk took out a gun, killed the player, and the one along just watched.
#[test]
fn a_clerk_with_a_gun_is_answered_and_one_who_gives_up_is_not() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4)]);
    // Next door, closer to the player than who works here.
    let neighbor = p.someone(CLERKS, [3.0, 30.0, 30.0]);
    p.change(neighbor, |x| x.surrendered = true);
    p.change(clerk, |x| x.interior = STORE_ROOM);
    p.game.sites[0][2] = 2;
    p.change(clerk, |x| x.task = Task::Fight(PLAYER));
    p.seconds(2.5);
    assert_eq!(p.task(keys[0]), Task::Fight(clerk), "{:#?}", p.game.log_text);
    p.change(clerk, |x| (x.task, x.surrendered) = (Task::Still, true));
    p.seconds(2.0);
    assert_eq!(p.covers(keys[0]), Some(clerk), "{:#?}", p.game.log_text);
    // On their own they also pick up the money, and go back to what they were doing.
    let money = p.pile(3, [2.0, 36.0, 30.0]);
    p.seconds(1.0);
    p.move_pile(money, [0.3, 0.0, 0.0]);
    p.seconds(12.0);
    assert!(p.game.objects.iter().all(|o| o.id != money) && p.covers(keys[0]) == Some(clerk), "{:#?}", p.game.log_text);
    p.correct();
}

#[test]
fn nobody_is_left_behind_in_the_shots_of_the_way_out() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4), Some(7)]);
    p.rob(clerk);
    p.game.wanted = true;
    p.seconds(4.0);
    let cop = p.someone(POLICE, [10.0, 0.0, 30.0]);
    p.change(cop, |x| (x.task, x.health, x.whole) = (Task::Fight(PLAYER), 100_000, 100_000));
    p.walk([0.0, 18.0, 30.0], 3.0);
    (p.game.interior, p.game.sites[0][2]) = (0, 3);
    p.walk([0.0, 5.0, 30.0], 3.0);
    p.seconds(1.0);
    assert!(keys.iter().all(|k| p.task(*k) == Task::Fight(cop)), "{:#?}", p.game.log_text);
    // The player gets in a vehicle with the police still firing: they come too, and stay in it.
    let car = p.drive();
    p.seconds(10.0);
    assert!(keys.iter().all(|k| p.body(*k).unwrap().seat.is_some_and(|s| s.0 == car)), "{:#?}", p.game.log_text);
    p.walk([0.0, -60.0, 30.0], 12.0);
    assert!(keys.iter().all(|k| p.body(*k).unwrap().seat.is_some()), "{:#?}", p.game.log_text);
    p.correct();
}

/// On foot the player runs from the police: they stop fighting and come after, as many times as it takes.
#[test]
fn on_foot_they_do_not_stay_fighting_while_the_player_leaves() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4)]);
    p.rob(clerk);
    p.game.wanted = true;
    p.seconds(3.0);
    p.walk([0.0, 18.0, 30.0], 3.0);
    (p.game.interior, p.game.sites[0][2]) = (0, 3);
    let cop = p.someone(POLICE, [12.0, 14.0, 30.0]);
    p.change(cop, |x| (x.task, x.health, x.whole) = (Task::Fight(PLAYER), 100_000, 100_000));
    p.seconds(3.0);
    assert_eq!(p.task(keys[0]), Task::Fight(cop), "{:#?}", p.game.log_text);
    // This one does not chase anyone.
    p.change(cop, |x| x.up_at = i32::MAX);
    p.walk([0.0, -34.0, 30.0], 6.0);
    p.seconds(12.0);
    let (at, me) = (p.body(keys[0]).unwrap().pos, p.game.player.unwrap());
    assert!(distance(at, me) < 20.0, "{:.0} m behind: {:#?}", distance(at, me), p.game.log_text);
    p.correct();
}

#[test]
fn outside_a_robbery_they_answer_who_shoots_at_the_player() {
    let mut p = Session::working(for_sale());
    let key = p.member(Job::Guard, Some(4));
    p.g_mut().follow(0, true);
    p.go(STREET, 0);
    p.gather();
    let thug = p.someone(0x02B8_FA80, [10.0, 0.0, 30.0]);
    p.change(thug, |x| x.task = Task::Fight(PLAYER));
    p.seconds(2.5);
    assert_eq!(p.task(key), Task::Fight(thug), "{:#?}", p.game.log_text);
    p.change(thug, |x| (x.task, x.surrendered) = (Task::Still, true));
    p.seconds(12.0);
    p.gather();
    assert_eq!(p.log_text("is being robbed"), 0);
    p.correct();
}

/// What cuts a robbery short leaves nobody with a part, and the money already picked up stays with the gang.
#[test]
fn a_robbery_can_be_cut_short() {
    let mut p = Session::working(for_sale());
    let (keys, clerk) = p.enter_store(&[Some(4), Some(7)]);
    p.rob(clerk);
    p.seconds(4.0);
    // Everyone is told to go home.
    (0..2).for_each(|i| _ = p.g_mut().follow(i, false));
    p.seconds(2.0);
    assert!(keys.iter().all(|k| p.body(*k).is_none_or(|x| !matches!(x.task, Task::Cover(_) | Task::CoverFrom(..)))), "{:#?}", p.game.log_text);
    // Nobody comes out of nowhere into a store: they are waiting outside.
    (0..2).for_each(|i| _ = p.g_mut().follow(i, true));
    p.game.sites[0][2] = 3;
    p.go([0.0, 10.0, 30.0], 0);
    p.gather();
    p.walk([0.0, 18.0, 30.0], 1.5);
    (p.game.interior, p.game.sites[0][2]) = (STORE_ROOM, 2);
    p.walk([0.0, 30.0, 30.0], 1.5);
    p.seconds(6.0);
    assert!(keys.iter().any(|k| p.covers(*k) == Some(clerk)), "{:#?}", p.game.log_text);
    // A mission of the story starts right there, with some money already picked up.
    let money = p.pile(3, [2.0, 36.0, 30.0]);
    p.seconds(1.0);
    p.move_pile(money, [0.3, 0.0, 0.0]);
    p.seconds(12.0);
    assert_eq!(p.log_text("picked up $"), 1, "{:#?}", p.game.log_text);
    p.game.mission = true;
    p.seconds(3.0);
    assert_eq!(p.standing(), 0);
    p.game.mission = false;
    p.seconds(3.0);
    // Another save, in the middle of one.
    p.load();
    p.seconds(3.0);
    assert_eq!(p.log_text("Haul("), 0, "nobody tells of a robbery of another save");
    p.correct();
}

// The doors of the headquarters ------------------------------------------------------------------------------------

/// A flat in the ground of the gang: its door, one that is only painted on the same wall, and the number of the interior.
/// The state of a group of lights that nobody took from the hours of the game.
const OF_THE_HOURS: u32 = 0x7777;
const FRONT: u64 = 0x6812_AB5A_722A_B8AD;
const PAINTED: u64 = 0xC9AA_8037_93A5_E682;
const FLAT: i32 = 901;
const TO_FIT: &str = "PUT A KEYPAD HERE";
const TO_OPEN: &str = "Open";
const KEEP_OPEN: &str = "Keep open";
const KEEP_CLOSED: &str = "Keep closed";
const TAKE_OFF: &str = "Remove the keypad";

fn a_door(number: u64, pos: V3, heading: f32) -> Leaf {
    Leaf { number, id: 600_000 + (number & 0xFFFF), pos, heading, width: 1.1, painted: false, here_at: None, was_locked: true, locked: true, was_stuck: false, stuck: false, open: 0.0, wants: 0.0, until: 0, walls: [2.0; 2], touched: false, was_open: false, stays_open: false, real_at: 0 }
}

impl Session {
    /// The street is to the south of the door and the flat to the north. The player is on the street, in front of it.
    fn add_flat(&mut self) {
        let [x, y, z] = near(for_sale(), 10.0, -12.0);
        self.game.rooms.push((FLAT, 0xF1A7_0000_0000_0001, [x, y + 9.0, z], 9.0));
        let painted = Leaf { painted: true, ..a_door(PAINTED, [x + 3.45, y, z - 1.0], 0.0) };
        self.game.doors = vec![painted, a_door(FRONT, [x - 0.55, y, z - 1.0], 0.0)];
    }
    /// Somebody took the keypad off this door before: it goes back by hand.
    fn with_flat() -> Self {
        let mut p = Session::working(for_sale());
        p.add_flat();
        p.g_mut().plain.push(Door::mark(FRONT));
        p.outside();
        p.seconds(1.0);
        p
    }
    /// The same, with the keypad already there, the code 1234 and the door kept closed.
    fn with_keypad() -> Self {
        let mut p = Session::with_flat();
        p.press_prompt(TO_FIT);
        p.g_mut().code = Some(1234);
        p.g_mut().doors[0].open = false;
        p.seconds(4.0);
        assert_eq!((p.g().doors.len(), p.keypads().len()), (1, 2), "{:#?}", p.game.log_text);
        p
    }
    fn outside(&mut self) {
        self.go(near(for_sale(), 10.0, -13.2), 0);
    }
    fn inside(&mut self) {
        self.go(near(for_sale(), 10.0, -10.8), FLAT);
    }
    fn front(&self) -> &Leaf {
        self.game.doors.iter().find(|d| d.number == FRONT).unwrap()
    }
    fn is_shut(&self) -> bool {
        self.front().locked && self.front().open < 0.01
    }
    fn has(&self, text: &str) -> bool {
        self.game.dots.iter().any(|b| b.text.contains(text))
    }
    fn write(&mut self, digits: &str) {
        digits.bytes().for_each(|d| self.key(d));
    }
    /// The keypads on the walls, from south to north.
    fn keypads(&self) -> Vec<&Object> {
        let mut v: Vec<&Object> = self.game.objects.iter().filter(|o| o.model == keypad() && o.vanishes_at == i32::MAX).collect();
        v.sort_by(|a, b| a.pos[1].total_cmp(&b.pos[1]));
        v
    }
}

#[test]
fn only_who_knows_the_code_gets_in_from_the_street() {
    let mut p = Session::with_flat();
    p.game.in_hand_now = 0x77;
    // The one next door is only painted on the wall.
    p.go(near(for_sale(), 14.0, -13.2), 0);
    p.seconds(1.0);
    assert!(!p.has(TO_FIT) && p.log_text(": Painted") == 1, "{:#?}", p.game.log_text);
    p.outside();
    p.seconds(1.0);
    p.press_prompt(TO_FIT);
    p.seconds(4.0);
    let d = p.g().doors[0];
    assert_eq!((d.id, d.open, d.faces_out, d.was_free, d.width, d.by), (FRONT, true, false, false, 1.1, JASON), "it faces the flat: {:#?}", p.game.log_text);
    // One on each side, at the height of the hand, each one in the room it is in. So that nobody mixes them up, one is next
    // to the handle and the other to the hinge.
    let [x, y, z] = p.front().pos;
    let pads = p.keypads();
    assert_eq!(pads.iter().map(|o| o.interior).collect::<Vec<_>>(), [0, FLAT], "{:#?}", p.game.log_text);
    for (o, side, away) in [(pads[0], -1.0, x - pads[0].pos[0]), (pads[1], 1.0, pads[1].pos[0] - x - 1.1)] {
        assert!((0.1..0.4).contains(&away) && (o.pos[1] - y - side * 0.1).abs() < 0.01 && (o.pos[2] - z + 0.08).abs() < 0.03, "{:?} from {x} {y} {z}", o.pos);
        assert!((o.heading.cos() + side).abs() < 0.01, "looks out of the wall: {}", o.heading);
    }
    // Who put the first one chooses the code of the gang there and then.
    assert_eq!((p.m.screen(), p.game.camera.map(|c| c.1), p.game.no_body), (Some(Screen::Keypad(0)), Some(true), true), "{:#?}", p.game.log_text);
    p.write("1234");
    assert_eq!((p.m.screen(), p.g().code), (Some(Screen::Keypad(0)), None), "it is written, and not chosen yet");
    p.key(ENTER);
    assert_eq!((p.m.screen(), p.g().code), (None, Some(1234)));
    p.seconds(1.0);
    // Anyone goes through, until somebody says otherwise.
    assert!(!p.front().locked && p.g().doors[0].open && p.game.in_hand_now == 0x77, "{:?} {:X}", p.front(), p.game.in_hand_now);
    assert_eq!(p.options(), [TO_OPEN, KEEP_CLOSED, TAKE_OFF], "{:#?}", p.game.log_text);
    assert_eq!(p.game.options.iter().map(|o| (o.action, o.ring > 0)).collect::<Vec<_>>(), [(LINE_KEYS[0], false), (LINE_KEYS[1], true), (LINE_KEYS[2], true)]);
    p.hold_line(KEEP_CLOSED, 1.0);
    p.seconds(3.0);
    assert!(p.is_shut() && !p.g().doors[0].open, "closed with somebody next to it: {:?} {:#?}", p.front(), p.game.log_text);
    assert_eq!(p.options(), [TO_OPEN, KEEP_OPEN, TAKE_OFF]);
    // Wrong, and then right: the last digit is enough.
    p.press_option(TO_OPEN);
    p.write("9999");
    p.seconds(2.0);
    assert!(p.m.screen() == Some(Screen::Keypad(0)) && p.is_shut());
    p.write("1234");
    assert_eq!(p.m.screen(), None);
    p.seconds(3.0);
    assert!(p.front().open > 0.9 && p.options() == [KEEP_OPEN, TAKE_OFF], "{:?} {:?}", p.front(), p.options());
    // It waits for whoever is next to it, and closes and locks behind the player.
    p.inside();
    p.seconds(8.0);
    assert!(p.front().open > 0.9, "{:?}", p.front());
    p.go(near(for_sale(), 10.0, -8.0), FLAT);
    p.seconds(6.0);
    assert!(p.is_shut() && !p.g().doors[0].open && p.game.options.is_empty(), "{:?}", p.front());
    // From inside nobody asks for anything.
    p.inside();
    p.seconds(1.0);
    p.press_option(TO_OPEN);
    assert_eq!(p.m.screen(), None);
    p.seconds(3.0);
    assert!(p.front().open > 0.9);
    p.go(near(for_sale(), 10.0, -16.0), 0);
    p.seconds(8.0);
    assert!(p.is_shut(), "{:?}", p.front());
    assert!(p.game.doors[0].number == PAINTED && !p.game.doors[0].touched, "the doors of the others are left alone");
    assert!(p.game.lines[1] <= 70, "{} lines looked along in one frame", p.game.lines[1]);
    p.correct();
}

#[test]
fn what_changes_the_door_for_good_is_held() {
    for silent in [false, true] {
        let mut p = Session::with_keypad();
        p.game.silent_rings = silent;
        // Not long enough.
        for line in [KEEP_OPEN, TAKE_OFF] {
            p.hold_line(line, 0.5);
            assert!(p.m.screen().is_none() && p.g().doors.len() == 1 && !p.g().doors[0].open, "{line}");
        }
        p.hold_line(KEEP_OPEN, 1.4);
        assert_eq!(p.m.screen(), Some(Screen::Keypad(0)), "from the street it still asks for the code: {:#?}", p.game.log_text);
        p.write("1234");
        p.seconds(3.0);
        assert!(p.front().open > 0.9 && p.g().doors[0].open, "{:?}", p.front());
        // It closes by itself, as any other door, and is not locked.
        p.go(near(for_sale(), 10.0, -18.0), 0);
        p.seconds(20.0);
        assert!(p.front().open < 0.01 && !p.front().locked && p.g().doors[0].open, "{:?}", p.front());
        // Closing it asks for nothing, and it does not matter who is next to it.
        p.outside();
        p.hold_line(KEEP_CLOSED, 1.4);
        p.seconds(3.0);
        assert!(p.is_shut() && !p.g().doors[0].open, "{:?}", p.front());
        // While it is open for the player there is no code again.
        p.press_option(TO_OPEN);
        p.write("1234");
        p.seconds(1.0);
        p.hold_line(KEEP_OPEN, 1.4);
        assert_eq!((p.m.screen(), p.g().doors[0].open), (None, true), "{:#?}", p.game.log_text);
        // From the inside, held too; the key that is still down does not undo it.
        p.inside();
        p.hold_line(KEEP_CLOSED, 4.0);
        p.seconds(4.0);
        assert!(p.is_shut() && !p.g().doors[0].open, "{:?}", p.front());
        p.hold_line(KEEP_OPEN, 1.4);
        assert!(p.m.screen().is_none() && p.g().doors[0].open);
        p.correct();
    }
}

/// Far away the game takes the door, and makes it again as it was: another thing with the same number, which its list of
/// things around may leave out.
#[test]
fn the_door_is_still_the_gangs_after_the_area_is_loaded_again() {
    for open in [false, true] {
        let mut p = Session::with_keypad();
        p.inside();
        if open {
            p.hold_line(KEEP_OPEN, 1.4);
            p.seconds(3.0);
        }
        let was = p.front().id;
        for round in 0..3 {
            if round < 2 {
                p.go(STREET, 0);
                p.seconds(5.0);
                assert!(p.front().here_at.is_none() && p.keypads().is_empty());
            } else {
                p.load();
            }
            p.outside();
            p.seconds(8.0);
            assert_ne!(p.front().id, was);
            assert_eq!((p.keypads().len(), p.front().locked), (2, !open), "round {round}: {:#?}", p.game.log_text);
            assert_eq!(p.options(), [TO_OPEN, if open { KEEP_CLOSED } else { KEEP_OPEN }, TAKE_OFF]);
            assert!(!p.has(TO_FIT));
        }
        p.press_option(TO_OPEN);
        assert_eq!(p.m.screen(), if open { None } else { Some(Screen::Keypad(0)) });
        p.correct();
    }
}

/// Put from the inside, the code was asked of who was already in, and the street came in without one.
#[test]
fn the_keypad_knows_which_side_is_the_street() {
    let [x, y, z] = near(for_sale(), 10.0, -12.0);
    // Turned the other way around, the hinge is on the other side of the same opening.
    for turned in [false, true] {
        for from_inside in [false, true] {
            for whole in [false, true] {
                let what = format!("turned {turned}, from inside {from_inside}, all of it one interior {whole}");
                let mut p = Session::with_flat();
                if turned {
                    p.game.doors = vec![a_door(FRONT, [x + 0.55, y, z - 1.0], std::f32::consts::PI)];
                }
                if whole {
                    // The corridor too: what tells the sides apart is where the things of the gang are.
                    p.game.rooms.retain(|r| r.0 != FLAT);
                    p.game.rooms.push((FLAT, 0xF1A7_0000_0000_0001, [x, y, z], 6.0));
                }
                p.go([x, if from_inside { y + 1.2 } else { y - 1.2 }, z], if from_inside || whole { FLAT } else { 0 });
                p.seconds(1.0);
                p.press_prompt(TO_FIT);
                p.g_mut().code = Some(1234);
                p.g_mut().doors[0].open = false;
                p.seconds(3.0);
                assert_eq!(p.g().doors[0].faces_out, turned, "{what}: {:#?}", p.game.log_text);
                assert_eq!(p.keypads().len(), 2, "{what}");
                for inside in [true, false] {
                    p.go([x, if inside { y + 1.2 } else { y - 1.2 }, z], if inside || whole { FLAT } else { 0 });
                    p.press_option(TO_OPEN);
                    assert_eq!(p.m.screen(), if inside { None } else { Some(Screen::Keypad(0)) }, "{what}");
                    // It waits for whoever is next to it.
                    p.go([x, y - 8.0, z], 0);
                    p.seconds(8.0);
                    assert!(p.is_shut(), "{what}");
                }
                p.correct();
            }
        }
    }
}

#[test]
fn the_keypad_works_with_the_arrows_and_with_a_pad() {
    for by_pad in [false, true] {
        let mut p = Session::with_keypad();
        p.g_mut().code = None;
        let press = |p: &mut Session, t: u8| match [TOP, BOTTOM, LEFT, RIGHT].iter().position(|x| *x == t) {
            _ if !by_pad => p.key(t),
            Some(i) => p.button(1 << i),
            None => p.button(if t == ENTER { 0x1000 } else { 0x2000 }),
        };
        p.press_option(TO_OPEN);
        // From one second to the next nobody goes from the keyboard to a pad.
        p.seconds(0.5);
        // From the 5: 4, and three times 1. The green key is next.
        [LEFT, ENTER, TOP, ENTER, ENTER, ENTER, ENTER].iter().for_each(|t| press(&mut p, *t));
        assert_eq!((p.m.screen(), p.g().code), (None, Some(4111)), "by pad {by_pad}: {:#?}", p.game.log_text);
        p.go(near(for_sale(), 10.0, -20.0), 0);
        p.seconds(8.0);
        // Back leaves the door as it was, and so does being hit.
        p.outside();
        p.press_option(TO_OPEN);
        p.seconds(0.5);
        press(&mut p, BACK);
        p.seconds(1.0);
        assert_eq!((p.m.screen(), p.game.crouches, p.game.leftovers()), (None, 0, vec![]), "by pad {by_pad}");
        p.press_option(TO_OPEN);
        assert_eq!(p.m.screen(), Some(Screen::Keypad(0)));
        p.game.player_health -= 20;
        p.frames(3);
        assert_eq!(p.m.screen(), None, "nobody stays behind the camera while somebody hits them");
        p.seconds(2.0);
        assert!(p.is_shut());
        p.correct();
    }
}

#[test]
fn whoever_goes_with_the_player_comes_through_the_door_too() {
    let mut p = Session::with_keypad();
    let key = p.member(Job::Guard, Some(4));
    p.g_mut().follow(0, true);
    p.go(near(for_sale(), 10.0, -20.0), 0);
    p.gather();
    // They stay behind: the door waits for them, but not forever.
    p.game.group_walks = false;
    p.outside();
    let h = p.m.cast().get(Who::Member(key)).unwrap().h[0];
    let put = |p: &mut Session, dy: f32| {
        let at = near(for_sale(), 10.4, dy);
        p.change(h, |x| x.pos = at);
    };
    put(&mut p, -16.0);
    p.press_option(TO_OPEN);
    p.write("1234");
    p.seconds(2.0);
    p.inside();
    p.go(near(for_sale(), 10.0, -7.0), FLAT);
    p.seconds(6.0);
    assert!(p.front().open > 0.9, "somebody is still coming: {:#?}", p.game.log_text);
    (0..=16).for_each(|i| {
        put(&mut p, -16.0 + i as f32 * 0.4);
        p.frames(6);
        assert!(p.front().open > 0.5 || i > 14, "closed on them, {i}");
    });
    p.go(near(for_sale(), 10.0, -7.0), FLAT);
    p.seconds(8.0);
    assert!(p.is_shut(), "{:?}", p.front());
    // Left outside for good.
    put(&mut p, -16.0);
    p.inside();
    p.press_option(TO_OPEN);
    p.go(near(for_sale(), 10.0, -7.0), FLAT);
    p.seconds(24.0);
    assert!(p.is_shut(), "{:?}", p.front());
    // At the door, with the player on the other side: it opens for them.
    put(&mut p, -13.0);
    p.seconds(3.0);
    assert!(p.front().open > 0.9, "{:?} {:#?}", p.front(), p.game.log_text);
    p.correct();
}

#[test]
fn the_phone_opens_locks_and_takes_the_keypad_off() {
    // One that is locked by nature, and one that anybody could open.
    for was_locked in [true, false] {
        let mut p = Session::with_flat();
        p.game.doors.iter_mut().for_each(|d| (d.was_locked, d.locked) = (was_locked, was_locked));
        p.seconds(1.0);
        assert_eq!(p.has(TO_FIT), was_locked, "the button is only for the ones that do not open");
        p.open_on_phone();
        p.page(Screen::Base);
        p.page(Screen::Doors);
        p.seconds(1.0);
        p.choose(|a| *a == Act::Fit);
        p.g_mut().code = Some(1234);
        p.seconds(4.0);
        assert_eq!((p.g().doors.len(), p.g().doors[0].was_free), (1, !was_locked), "{:#?}", p.game.log_text);
        assert!(!p.front().locked && p.keypads().len() == 2);
        // Kept closed, and opened for once.
        p.page(Screen::Door(0));
        p.choose(|a| *a == Act::Door(0));
        p.seconds(4.0);
        assert!(p.is_shut());
        p.choose(|a| *a == Act::OpenDoor(0));
        p.seconds(4.0);
        assert!(p.front().open > 0.9 && !p.g().doors[0].open);
        p.go(near(for_sale(), 10.0, -20.0), 0);
        p.seconds(20.0);
        assert!(p.is_shut());
        p.outside();
        // The sides the other way around, next to it.
        let side = p.g().doors[0].faces_out;
        p.choose(|a| *a == Act::Turn(0));
        assert_eq!(p.g().doors[0].faces_out, !side);
        p.choose(|a| *a == Act::Turn(0));
        p.choose(|a| *a == Act::RemoveDoor(0));
        p.key(ENTER);
        p.seconds(5.0);
        assert!(p.g().doors.is_empty() && p.keypads().is_empty(), "{:#?}", p.game.log_text);
        assert_eq!((p.front().locked, p.front().open < 0.01), (was_locked, true), "back to what it was");
        p.put_phone_away();
        p.seconds(2.0);
        assert_eq!(p.has(TO_FIT), was_locked);
        p.correct();
    }
}

/// In a mission the gang is not there, and its doors are as the game has them. Then everything comes back.
#[test]
fn in_a_mission_the_doors_are_of_the_game() {
    let mut p = Session::with_keypad();
    p.inside();
    p.hold_line(KEEP_OPEN, 1.4);
    p.seconds(4.0);
    p.game.mission = true;
    p.seconds(8.0);
    assert!(p.is_shut() && p.keypads().is_empty() && p.g().doors[0].open && p.game.options.is_empty(), "{:?} {:?}", p.front(), p.game.options);
    p.game.mission = false;
    p.seconds(8.0);
    assert!(!p.front().locked && p.keypads().len() == 2, "{:#?}", p.game.log_text);
    // With another headquarters the place is still of the gang, and so are its doors.
    let other = (0..PLACES.len()).filter(|i| PLACES[*i].owner == LOCALS).max_by_key(|i| PLACES[*i].price).unwrap();
    p.g_mut().settle(Hq { place: other as u8, pos: PLACES[other].pos });
    p.seconds(8.0);
    assert!(p.g().doors[0].open && !p.front().locked && p.keypads().len() == 2, "{:#?}", p.game.log_text);
    // The place that is left takes them along, and the door is as the game had it.
    p.g_mut().abandon(for_sale() as u8);
    p.seconds(8.0);
    assert!(p.g().doors.is_empty() && p.is_shut() && p.keypads().is_empty() && p.game.options.is_empty(), "{:#?}", p.game.log_text);
    p.correct();
}

/// The game says that the door is there before the walls around it.
#[test]
fn the_keypads_come_back_even_if_the_walls_take_long() {
    let mut p = Session::with_keypad();
    p.seconds(5.0);
    p.game.doors.iter_mut().for_each(|d| d.walls = [0.0; 2]);
    p.load();
    p.seconds(2.0);
    assert_eq!((p.g().doors.len(), p.keypads().len()), (1, 0), "{:#?}", p.game.log_text);
    p.game.doors.iter_mut().for_each(|d| d.walls = [2.0; 2]);
    p.seconds(5.0);
    assert_eq!(p.keypads().len(), 2, "{:#?}", p.game.log_text);
    p.correct();
}

/// The door of who lives next door is as close, and it is not of the headquarters.
#[test]
fn only_the_doors_of_the_headquarters_take_a_keypad() {
    let area = of_place(for_sale() as u8);
    for (past_the_edge, is_ours) in [(0.5, false), (-0.5, true)] {
        let mut p = Session::working(for_sale());
        let [x, y, z] = [area.center[0] + area.radius + past_the_edge, area.center[1], area.center[2]];
        p.game.doors = vec![a_door(FRONT, [x, y - 0.55, z], std::f32::consts::FRAC_PI_2)];
        p.go([x - 1.1, y, z + 1.0], 0);
        p.seconds(2.0);
        assert!(area.holds(p.game.player.unwrap()));
        assert_eq!(p.has(TO_FIT), is_ours, "{past_the_edge}: {:#?}", p.game.log_text);
        p.correct();
    }
}

/// Another save comes in with the player in front of a keypad: the camera of the game and the body of the player are back.
#[test]
fn a_save_that_comes_in_with_the_keypad_open_leaves_nobody_hidden() {
    for goes_away in [true, false] {
        let mut p = Session::with_keypad();
        p.seconds(5.0);
        p.press_option(TO_OPEN);
        assert!(p.game.no_body && p.game.camera.is_some());
        if goes_away {
            p.load();
        } else {
            p.game.new_world();
            p.seconds(1.0);
        }
        assert!(p.m.screen().is_none() && p.game.camera.is_none() && !p.game.no_body, "{:#?}", p.game.log_text);
        p.seconds(8.0);
        p.press_option(TO_OPEN);
        p.write("1234");
        p.seconds(3.0);
        assert!(p.front().open > 0.9, "{:#?}", p.game.log_text);
        p.correct();
    }
}

#[test]
fn a_number_that_was_already_down_does_not_write() {
    let mut p = Session::with_keypad();
    KEYS.with_borrow_mut(|k| k[b'5' as usize] = true);
    p.press_option(TO_OPEN);
    p.frames(5);
    KEYS.with_borrow_mut(|k| k[b'5' as usize] = false);
    p.frames(2);
    assert_eq!(p.m.screen(), Some(Screen::Keypad(0)));
    p.write("1234");
    assert_eq!(p.m.screen(), None, "{:#?}", p.game.log_text);
    p.seconds(3.0);
    assert!(p.front().open > 0.9);
    p.correct();
}

#[test]
fn a_door_without_a_wall_next_to_it_takes_no_keypad() {
    // The flat has a wall and the street does not; none of them has one; and it is too narrow for a whole keypad.
    for walls in [[2.0, 0.0], [0.0; 2], [0.2; 2]] {
        let mut p = Session::with_flat();
        p.game.doors.iter_mut().for_each(|d| d.walls = walls);
        p.press_prompt(TO_FIT);
        p.seconds(1.0);
        assert!(p.g().doors.is_empty() && p.game.subtitles.iter().any(|t| t.contains("There is no wall")), "{:?}", p.game.subtitles);
        p.inside();
        p.seconds(1.0);
        p.press_prompt(TO_FIT);
        p.seconds(9.0);
        let n = (walls[0] > 1.0) as usize;
        assert_eq!((p.g().doors.len(), p.keypads().len()), (n, n), "{walls:?}: {:#?}", p.game.log_text);
        p.correct();
    }
}

/// The headquarters used to be able to be in a home of the player: that save opens without one, and says so.
#[test]
fn a_headquarters_in_a_home_is_left_with_everything_safe() {
    let mut p = Session::with_keypad();
    p.member(Job::Sell, Some(2));
    p.g_mut().cash = 4_321;
    p.seconds(8.0);
    let old = String::from_utf8(p.game.saves["vicecrew"].clone()).unwrap();
    let mut lines: Vec<&str> = old.split('\n').collect();
    lines[3] = "-1 -475.31 1230.96 8.09";
    p.game.saves.insert("vicecrew".into(), lines.join("\n").into_bytes());
    p.load();
    p.seconds(6.0);
    let g = p.g();
    assert_eq!((g.hq, g.placed().count(), g.crew.len(), g.cash), (None, 0, 1, 4_321), "{:#?}", p.game.log_text);
    assert!(g.doors.iter().all(Door::is_as_given), "the place is still of the gang, and its door comes with a keypad: {:?}", g.doors);
    assert!(p.game.messages.iter().any(|m| m.0.contains("A home is no good")), "{:?}", p.game.messages);
    p.correct();
}

/// The doors to the street of a place of the gang come with a keypad and locked, and the code is chosen by who uses the first.
#[test]
fn the_doors_to_the_street_come_with_a_keypad_and_locked() {
    let mut p = Session::working(for_sale());
    p.add_flat();
    p.game.doors.iter_mut().for_each(|d| (d.was_locked, d.locked) = (false, false));
    p.outside();
    p.seconds(4.0);
    let d = p.g().doors[0];
    assert_eq!((p.g().doors.len(), d.id, d.is_as_given(), d.was_free, d.faces_out, p.keypads().len()), (1, FRONT, true, true, false, 2), "{:#?}", p.game.log_text);
    assert!(p.is_shut() && !p.game.doors[0].touched && p.m.screen().is_none(), "{:?}", p.game.doors);
    // From the street, with no code yet: whoever wants to go in chooses it, and goes in.
    p.press_option(TO_OPEN);
    assert_eq!(p.m.screen(), Some(Screen::Keypad(0)));
    p.write("1234");
    p.key(ENTER);
    assert_eq!((p.m.screen(), p.g().code), (None, Some(1234)));
    p.seconds(3.0);
    assert!(p.front().open > 0.9 && !p.g().doors[0].open, "{:?}", p.front());
    p.inside();
    p.go(near(for_sale(), 10.0, -8.0), FLAT);
    p.seconds(8.0);
    assert!(p.is_shut(), "{:?}", p.front());
    // From the inside nobody asks for it.
    p.inside();
    p.seconds(1.0);
    p.press_option(TO_OPEN);
    p.seconds(3.0);
    assert!(p.m.screen().is_none() && p.front().open > 0.9);
    // Another game of the same save finds the same keypad there.
    p.go(near(for_sale(), 10.0, -18.0), 0);
    p.seconds(8.0);
    p.load();
    p.seconds(4.0);
    assert_eq!((p.g().doors.len(), p.g().code, p.keypads().len()), (1, Some(1234), 2), "{:#?}", p.game.log_text);
    // Taken off, none comes back by itself, not even in the next game, and the door is as the game had it.
    p.inside();
    p.seconds(1.0);
    p.hold_line(TAKE_OFF, 1.4);
    p.seconds(8.0);
    assert!(p.g().doors.is_empty() && p.keypads().is_empty() && !p.front().locked, "{:#?}", p.game.log_text);
    p.load();
    p.seconds(6.0);
    assert!(p.g().doors.is_empty() && p.keypads().is_empty() && !p.front().locked, "{:#?}", p.game.log_text);
    p.correct();
}

/// The doors between two rooms stay wide open, whatever the game had, for as long as the place is of the gang.
#[test]
fn the_doors_between_two_rooms_stay_open() {
    const HALL_DOOR: u64 = 0x1111_2222_3333_4444;
    let mut p = Session::working(for_sale());
    p.add_flat();
    let [x, y, z] = near(for_sale(), 10.0, -12.0);
    p.game.doors.push(a_door(HALL_DOOR, [x - 0.55, y + 5.0, z - 1.0], 0.0));
    let hall = |p: &Session| p.game.doors.iter().find(|d| d.number == HALL_DOOR).map(|d| (d.open > 0.9, d.locked)).unwrap();
    p.inside();
    p.seconds(4.0);
    assert_eq!((hall(&p), p.g().doors.len(), p.g().doors[0].id, p.keypads().len()), ((true, false), 1, FRONT, 2), "{:#?}", p.game.log_text);
    p.go([x, y + 4.0, z], FLAT);
    p.seconds(15.0);
    assert!(hall(&p) == (true, false) && p.options().is_empty(), "the game does not close it: {:?} {:?}", hall(&p), p.options());
    // A mission has it as the game made it, and so does whoever takes the place.
    p.game.mission = true;
    p.seconds(8.0);
    assert_eq!(hall(&p), (false, true), "{:#?}", p.game.log_text);
    p.game.mission = false;
    p.seconds(4.0);
    assert_eq!(hall(&p), (true, false), "{:#?}", p.game.log_text);
    // The game makes it again, closed, when the player is far.
    p.go([x + 300.0, y, z], 0);
    p.seconds(1.0);
    p.game.doors.iter_mut().for_each(|d| (d.open, d.wants, d.locked, d.stuck) = (0.0, 0.0, d.was_locked, d.was_stuck));
    p.inside();
    p.seconds(4.0);
    assert_eq!(hall(&p), (true, false), "{:#?}", p.game.log_text);
    p.g_mut().abandon(for_sale() as u8);
    p.seconds(8.0);
    assert!(hall(&p) == (false, true) && p.is_shut() && p.keypads().is_empty(), "{:#?}", p.game.log_text);
    p.correct();
}

/// In some places the game holds every door where it is, as soon as the area is loaded: the gang uses them like any other, and
/// they are held again when it goes.
#[test]
fn a_door_the_game_holds_in_place_is_like_any_other() {
    const HALL_DOOR: u64 = 0x1111_2222_3333_4444;
    const OTHER_HALL: u64 = 0x1111_2222_3333_5555;
    let mut p = Session::working(for_sale());
    p.add_flat();
    let [x, y, z] = near(for_sale(), 10.0, -12.0);
    p.game.doors.extend([a_door(HALL_DOOR, [x - 0.55, y + 5.0, z - 1.0], 0.0), a_door(OTHER_HALL, [x - 0.55, y + 8.0, z - 1.0], 0.0)]);
    // One only held, without a lock, and one only locked.
    p.game.doors.iter_mut().for_each(|d| (d.was_stuck, d.was_locked) = (d.number != OTHER_HALL, d.number != HALL_DOOR));
    p.game.doors.iter_mut().for_each(|d| (d.stuck, d.locked) = (d.was_stuck, d.was_locked));
    let all = |p: &Session| [FRONT, HALL_DOOR, OTHER_HALL].map(|n| p.game.doors.iter().find(|d| d.number == n).map(|d| (d.open > 0.9, d.locked, d.stuck)).unwrap());
    p.inside();
    p.seconds(4.0);
    assert_eq!((all(&p), p.g().doors.len(), p.keypads().len()), ([(false, true, false), (true, false, false), (true, false, false)], 1, 2), "{:#?}", p.game.log_text);
    p.press_option(TO_OPEN);
    p.seconds(3.0);
    assert_eq!(all(&p)[0], (true, false, false), "{:#?}", p.game.log_text);
    // Far away the game makes them again, and holds them again.
    p.go([x + 300.0, y, z], 0);
    p.seconds(1.0);
    p.game.doors.iter_mut().for_each(|d| (d.open, d.wants, d.locked, d.stuck) = (0.0, 0.0, d.was_locked, d.was_stuck));
    p.inside();
    p.seconds(4.0);
    assert_eq!(all(&p), [(false, true, false), (true, false, false), (true, false, false)], "{:#?}", p.game.log_text);
    p.g_mut().abandon(for_sale() as u8);
    p.seconds(8.0);
    assert_eq!(all(&p), [(false, true, true), (false, false, true), (false, true, false)], "{:#?}", p.game.log_text);
    p.correct();
}

/// With more apps than places, ViceCrew is alone on the second page of the phone: the player is told once where it is, it opens
/// from there, and on the first page every icon is of another app, also the one in the place it has on its own page.
#[test]
fn the_app_on_the_second_page_of_the_phone_opens_from_there() {
    const SAYS: &str = "next page of the phone";
    let told = |p: &Session| p.game.subtitles.iter().filter(|s| s.contains(SAYS)).count();
    let mut p = Session::working(for_sale());
    p.game.open_phone_anew();
    p.seconds(2.0);
    assert_eq!((told(&p), p.g().knows_page), (0, false), "there is only one page: {:?}", p.game.subtitles);
    p.game.phone = false;
    p.seconds(5.0);
    p.game.pages = 2;
    p.game.open_phone_anew();
    p.seconds(2.0);
    assert_eq!((told(&p), p.g().knows_page, p.game.held()), (1, true, [0; 3]), "{:#?}", p.game.log_text);
    for by_pad in [false, true] {
        let press = |p: &mut Session, t: u8| match [TOP, BOTTOM].iter().position(|x| *x == t) {
            _ if !by_pad => p.key(t),
            Some(i) => p.button(1 << i),
            None => p.button(if t == ENTER { 0x1000 } else { 0x2000 }),
        };
        (0..4).for_each(|_| press(&mut p, BOTTOM));
        p.seconds(0.5);
        assert_eq!((p.game.page, p.game.highlight), (1, APP));
        for _ in 0..2 {
            press(&mut p, ENTER);
            p.seconds(1.0);
            assert_eq!((p.m.screen(), p.game.others_opened), (Some(Screen::Home), 0), "{:#?}", p.game.log_text);
            press(&mut p, BACK);
            p.seconds(1.0);
            assert_eq!((p.m.screen(), p.game.phone, p.game.highlight), (None, true, APP));
        }
        // Back on the first page, right away: up to its first icon, which has the place of ViceCrew on the other one.
        (0..4).for_each(|_| press(&mut p, TOP));
        assert_eq!((p.game.page, p.game.highlight), (0, icon_at(0)));
        press(&mut p, ENTER);
        p.seconds(1.0);
        assert_eq!((p.m.screen(), p.game.others_opened), (None, 1), "{:#?}", p.game.log_text);
        p.game.phone = false;
        p.seconds(5.0);
        p.game.others_opened = 0;
        p.game.open_phone_anew();
        p.seconds(2.0);
        assert_eq!((told(&p), p.game.leftovers()), (1, vec![]), "only once");
    }
    // Nor in the next game.
    p.game.phone = false;
    p.seconds(6.0);
    p.load();
    p.seconds(2.0);
    p.game.open_phone_anew();
    p.seconds(2.0);
    assert_eq!((told(&p), p.g().knows_page), (1, true));
    p.game.phone = false;
    p.seconds(1.0);
    p.correct();
}

/// Who opened the app from its page already knows where it is.
#[test]
fn whoever_found_the_second_page_is_not_told_about_it() {
    let mut p = Session::working(for_sale());
    p.game.pages = 2;
    p.game.open_phone(APP);
    p.seconds(1.0);
    p.key(ENTER);
    p.seconds(1.0);
    assert_eq!((p.m.screen(), p.g().knows_page), (Some(Screen::Home), true), "{:#?}", p.game.log_text);
    p.put_phone_away();
    p.seconds(5.0);
    p.game.open_phone_anew();
    p.seconds(2.0);
    assert!(!p.game.subtitles.iter().any(|s| s.contains("next page of the phone")), "{:?}", p.game.subtitles);
    p.game.phone = false;
    p.seconds(1.0);
    p.correct();
}

/// With the phone in the hand, its keys are of what it shows: nothing around the player asks for one.
#[test]
fn nothing_asks_for_a_key_while_the_phone_is_in_the_hand() {
    let mut p = Session::with_keypad();
    p.outside();
    p.seconds(1.0);
    assert_eq!(p.options(), [TO_OPEN, KEEP_OPEN, TAKE_OFF]);
    p.game.open_phone(icon_at(0));
    p.seconds(1.0);
    assert!(p.options().is_empty(), "{:?}", p.options());
    p.game.phone = false;
    p.seconds(3.0);
    assert_eq!(p.options(), [TO_OPEN, KEEP_OPEN, TAKE_OFF]);
    let s = p.g().spot(Thing::Shelf(0)).unwrap();
    p.go([s.x, s.y - 1.5, s.z + 1.0], 0);
    p.seconds(1.0);
    assert!(p.has("PRODUCT SHELF"), "{:#?}", p.game.log_text);
    // VISE may not know the phone is there: the hand of the player says it.
    for lost in [false, true] {
        p.game.open_phone(icon_at(0));
        p.seconds(1.0);
        p.game.lost = lost;
        p.seconds(0.5);
        assert!(!p.has("PRODUCT SHELF"), "lost {lost}");
        p.game.phone = false;
        p.seconds(3.0);
        assert!(p.has("PRODUCT SHELF"), "lost {lost}: {:#?}", p.game.log_text);
    }
    p.correct();
}

/// From far away the game only makes a door of the leaf later: the mod looks at it again.
#[test]
fn a_leaf_that_becomes_a_door_later_is_found() {
    const HALL_DOOR: u64 = 0x1111_2222_3333_4444;
    let mut p = Session::working(for_sale());
    p.add_flat();
    let [x, y, z] = near(for_sale(), 10.0, -12.0);
    let real_at = p.game.frame + 8 * 30;
    p.game.doors.push(Leaf { real_at, ..a_door(HALL_DOOR, [x - 0.55, y + 5.0, z - 1.0], 0.0) });
    let is_open = |p: &Session| p.game.doors.iter().find(|d| d.number == HALL_DOOR).unwrap().open > 0.9;
    p.inside();
    p.seconds(6.0);
    assert!(!is_open(&p) && p.game.frame < real_at);
    p.seconds(14.0);
    assert!(is_open(&p), "{:#?}", p.game.log_text);
    p.correct();
}

/// The game leaves some of the doors to the street wide open: the gang closes them, and then they are like the others. Without
/// its keypad, which somebody took off, it stays as the game has it.
#[test]
fn a_door_to_the_street_the_game_leaves_open_is_closed() {
    const LAB: usize = 34;
    for plain in [false, true] {
        let mut p = Session::new();
        p.seconds(1.0);
        p.game.home = Some((of_place(LAB as u8).center, 40.0, 700));
        let [street, hall] = [1u64, 2].map(|n| n << 40 | 0x100 + n);
        p.game.doors = vec![a_door(street, [1799.75, 605.74, 2.14], 1.42), a_door(hall, [1816.86, 607.75, 3.34], -1.7)];
        p.game.doors.iter_mut().for_each(|d| (d.was_open, d.was_locked, d.locked) = (true, false, false));
        if plain {
            p.g_mut().plain.push(Door::mark(street));
        }
        p.settle_at(LAB);
        p.go([1809.0, 605.0, 3.3], 700);
        p.seconds(12.0);
        let is = |p: &Session, n: u64| p.game.doors.iter().find(|d| d.number == n).map(|d| (d.open > 0.9, d.locked)).unwrap();
        assert_eq!((is(&p, street), p.g().doors.len()), if plain { ((true, false), 0) } else { ((false, true), 1) }, "{:#?}", p.game.log_text);
        assert_eq!((p.log_text("the game leaves it open"), is(&p, hall)), (!plain as usize, (true, false)), "{:#?}", p.game.log_text);
        p.g_mut().abandon(LAB as u8);
        p.seconds(8.0);
        assert!(!is(&p, street).1 && !is(&p, hall).1, "neither was locked before: {:#?}", p.game.log_text);
        p.correct();
    }
}

/// The two leaves of a double door are one door: one keypad, and what one does the other does.
#[test]
fn a_double_door_is_one_door() {
    const OTHER: u64 = 0x5555_6666_7777_8888;
    let mut p = Session::working(for_sale());
    p.add_flat();
    let [x, y, z] = near(for_sale(), 10.0, -12.0);
    p.game.doors = vec![a_door(FRONT, [x - 1.1, y, z - 1.0], 0.0), a_door(OTHER, [x + 1.1, y, z - 1.0], std::f32::consts::PI)];
    p.game.doors.iter_mut().for_each(|d| d.walls = [0.0; 2]);
    p.game.boxes = [-3.0, 1.1].map(|dx| ([x + dx, y - 0.1, z - 1.0], [x + dx + 1.9, y + 0.1, z + 2.0], 1)).to_vec();
    let both = |p: &Session| p.game.doors.iter().map(|d| (d.open > 0.9, d.locked)).collect::<Vec<_>>();
    p.outside();
    p.seconds(6.0);
    assert_eq!((p.g().doors.len(), p.keypads().len(), both(&p)), (1, 2, vec![(false, true); 2]), "{:#?}", p.game.log_text);
    let [a, b] = [0, 1].map(|i| p.keypads()[i].pos);
    assert!((a[0] - b[0]).abs() > 2.0, "one at each end of the opening: {a:?} {b:?}");
    // Both halves are known by now: nobody measures the wall again.
    p.game.lines = [0; 2];
    p.seconds(4.0);
    assert!(p.game.lines[1] <= 40, "{} lines looked along in one frame", p.game.lines[1]);
    p.g_mut().code = Some(1234);
    p.press_option(TO_OPEN);
    p.write("1234");
    p.seconds(3.0);
    assert_eq!(both(&p), [(true, false); 2], "{:#?}", p.game.log_text);
    p.go([x, y - 9.0, z], 0);
    p.seconds(10.0);
    assert_eq!(both(&p), [(false, true); 2], "{:#?}", p.game.log_text);
    // Without its keypad, the other half does not get one.
    p.g_mut().take_off(0);
    p.outside();
    p.seconds(8.0);
    assert!(p.g().doors.is_empty() && p.keypads().is_empty(), "{:#?}", p.game.log_text);
    p.correct();
}

/// With wall at only one end of the door, the keypads are back to back, with a thin wall between them: there are two, and not
/// one more each time the mod looks for them. And if they are never there, the mod does not make them forever.
#[test]
fn keypads_back_to_back_do_not_multiply() {
    for swallows in [false, true] {
        let mut p = Session::working(for_sale());
        p.add_flat();
        let [x, y, z] = near(for_sale(), 10.0, -12.0);
        p.game.doors.remove(0);
        p.game.doors[0].walls = [0.0; 2];
        p.game.boxes = vec![([x - 3.0, y - 0.1, z - 1.0], [x - 0.55, y + 0.1, z + 2.0], 1)];
        p.outside();
        let mut made = std::collections::BTreeSet::new();
        for _ in 0..120 {
            p.seconds(0.5);
            made.extend(p.game.objects.iter().filter(|o| o.model == keypad()).map(|o| o.id));
            if swallows {
                p.game.objects.retain(|o| o.model != keypad());
            }
        }
        if swallows {
            assert!((2..=8).contains(&made.len()), "{} of them", made.len());
        } else {
            assert_eq!((made.len(), p.keypads().len()), (2, 2), "{:#?}", p.game.log_text);
        }
        p.correct();
    }
}

/// The doors of the places are known one by one: which are for the street, and to which side of them it is.
#[test]
fn the_doors_of_a_place_are_told_apart_even_if_the_game_says_it_is_all_one_interior() {
    const LAB: usize = 34;
    let mut p = Session::new();
    p.seconds(1.0);
    p.game.home = Some((of_place(LAB as u8).center, 40.0, 700));
    let [street, hall, fake] = [1u64, 2, 3].map(|n| n << 40 | 0x100 + n);
    p.game.doors = vec![a_door(street, [1799.75, 605.74, 2.14], 1.42), a_door(hall, [1816.86, 607.75, 3.34], -1.7), a_door(fake, [1820.16, 600.63, 2.74], 0.1)];
    p.settle_at(LAB);
    p.go([1809.0, 605.0, 3.3], 700);
    p.seconds(4.0);
    let d: Vec<(u64, bool)> = p.g().doors.iter().map(|d| (d.id, d.faces_out)).collect();
    assert_eq!(d, [(street, true)], "it faces west, and the lab is to the east: {:#?}", p.game.log_text);
    let is = |p: &Session, n: u64| p.game.doors.iter().find(|d| d.number == n).map(|d| (d.open > 0.9, d.locked, d.touched)).unwrap();
    assert_eq!((is(&p, street).1, is(&p, hall), is(&p, fake)), (true, (true, false, true), (false, true, false)), "{:#?}", p.game.log_text);
    // Turned around, the street is behind it.
    let mut p = Session::new();
    p.seconds(1.0);
    p.game.home = Some((of_place(LAB as u8).center, 40.0, 700));
    let mut turned = a_door(street, [1799.75, 605.74, 2.14], 1.42 + std::f32::consts::PI);
    turned.width = -1.1;
    p.game.doors = vec![turned];
    p.settle_at(LAB);
    p.go([1809.0, 605.0, 3.3], 700);
    p.seconds(4.0);
    assert_eq!(p.g().doors.iter().map(|d| (d.id, d.faces_out)).collect::<Vec<_>>(), [(street, false)], "{:#?}", p.game.log_text);
    p.correct();
}

/// The lights of a place of the gang are on, however the game left them, until somebody turns them off: on the wall or on the
/// phone. A mission has them as the game wants.
#[test]
fn the_lights_of_a_place_are_as_the_gang_left_them() {
    const LAB: usize = 34;
    let lamps = &LAMPS[LAB];
    let by_night: Vec<u32> = lamps.groups.iter().filter(|g| g.1 != 0).map(|g| g.0).collect();
    let mut p = Session::new();
    p.seconds(1.0);
    p.game.lamps = lamps.groups.iter().map(|g| (g.0, g.2)).collect();
    let is = |p: &Session, lit: bool| lamps.groups.iter().filter(|g| g.1 != 0).all(|g| p.game.lamps[&g.0] == if lit { g.1 } else { g.2 });
    p.settle_at(LAB);
    p.seconds(1.0);
    assert!(by_night.len() >= 2 && is(&p, true), "{:X?} {:#?}", p.game.lamps, p.game.log_text);
    // The game puts its own back.
    p.game.lamps.iter_mut().for_each(|l| *l.1 = OF_THE_HOURS);
    p.seconds(1.0);
    assert!(is(&p, true), "{:X?}", p.game.lamps);
    let by_day = lamps.groups.iter().find(|g| g.1 == 0).unwrap();
    assert_eq!(p.game.lamps[&by_day.0], OF_THE_HOURS, "the light of the day is of the game");
    // The switch, with the key of the lines.
    let [x, y, z] = lamps.switches[0];
    p.go([x + 0.5, y, z + 1.0], 700);
    p.seconds(1.0);
    assert_eq!(p.options(), ["Turn the lights off"], "{:#?}", p.game.log_text);
    p.press_option("Turn the lights off");
    p.seconds(1.0);
    assert!(is(&p, false) && p.game.lamps[&by_day.0] == by_day.2 && !p.g().is_lit(LAB as u8), "{:X?}", p.game.lamps);
    assert_eq!(p.options(), ["Turn the lights on"]);
    // They stay off in the next game.
    p.seconds(6.0);
    p.load();
    p.game.lamps = lamps.groups.iter().map(|g| (g.0, OF_THE_HOURS)).collect();
    p.seconds(3.0);
    assert!(is(&p, false) && !p.g().is_lit(LAB as u8), "{:X?} {:#?}", p.game.lamps, p.game.log_text);
    p.game.mission = true;
    p.seconds(3.0);
    assert!(p.game.lamps.values().all(|s| *s == OF_THE_HOURS), "{:X?}", p.game.lamps);
    p.game.mission = false;
    p.seconds(3.0);
    assert!(is(&p, false));
    // On the phone.
    p.open_on_phone();
    p.page(Screen::Base);
    p.choose(|a| *a == Act::Lights(LAB as u8));
    p.put_phone_away();
    p.seconds(1.0);
    assert!(is(&p, true) && p.game.lamps[&by_day.0] == OF_THE_HOURS, "{:X?}", p.game.lamps);
    // Far away the game has it all put away, and nothing is asked of it.
    p.go([x + 900.0, y, z], 0);
    p.game.lamps.clear();
    p.seconds(2.0);
    p.correct();
}

/// In the rooms of a place the map shows them, and nothing of the gang covers it: neither the crown nor the dots of who is not
/// really there.
#[test]
fn inside_a_place_the_map_does_not_have_the_icon_of_it() {
    for known in [false, true] {
        let place = for_sale();
        let mut p = Session::working(place);
        if known {
            p.game.explored = (0..PLACES.len()).collect();
        }
        p.seconds(4.0);
        let shows = |p: &Session| p.icons() + p.dressed().len();
        assert_eq!(shows(&p), 1, "{:#?}", p.game.log_text);
        let at = p.game.player.unwrap();
        p.go(at, 321);
        p.seconds(2.0);
        assert_eq!((shows(&p), p.without_icon()), (0, vec![place]), "{known}: {:#?}", p.game.log_text);
        p.go(at, 0);
        p.seconds(5.0);
        assert_eq!((shows(&p), p.icons() == 0), (1, known), "{known}: {:#?}", p.game.log_text);
        // Going in and out many times does not use up the tries of the crown.
        for _ in 0..12 {
            p.go(at, 321);
            p.seconds(1.0);
            p.go(at, 0);
            p.seconds(1.0);
        }
        p.seconds(5.0);
        assert_eq!((shows(&p), p.icons() == 0), (1, known), "{known}: {:#?}", p.game.log_text);
        p.correct();
    }
}

/// Who works at the place but is not in front of the player would be on the map right under the crown, and would keep the pointer
/// away from it. Over the rooms the player is in they do not show either: only the ones who are there do.
#[test]
fn the_dots_of_who_is_not_there_are_not_over_the_crown_or_the_rooms() {
    for refuse in [true, false] {
        let mut p = Session::working(for_sale());
        p.game.refuse_people = refuse;
        let key = p.member(Job::Guard, Some(2));
        p.seconds(8.0);
        let at = p.game.player.unwrap();
        let crown = door(for_sale() as u8);
        assert!(p.workers().iter().all(|w| (w.1[0] - crown[0]).hypot(w.1[1] - crown[1]) > 15.0), "{:?} {crown:?}", p.workers());
        assert!(!refuse || p.workers().is_empty(), "{:?}", p.workers());
        p.go(at, 321);
        p.seconds(4.0);
        assert_eq!((p.workers().len(), p.body(key).is_some()), (!refuse as usize, !refuse), "{:?}", p.workers());
        p.go(at, 0);
        p.seconds(2.0);
        assert!(p.workers().iter().all(|w| (w.1[0] - crown[0]).hypot(w.1[1] - crown[1]) > 15.0), "{:?} {crown:?}", p.workers());
    }
}

/// The game does not always give a hideout the figure of who has it at the start of the story: the crown is on it all the same.
#[test]
fn an_icon_with_an_unexpected_figure_gets_the_crown() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.game.explored = (0..PLACES.len()).collect();
    p.seconds(4.0);
    assert_eq!(p.dressed(), [place]);
    let other = of_a_gang();
    for i in [place, other] {
        p.game.official.get_mut(&i).unwrap().figure = 0x1234;
    }
    p.seconds(3.0);
    assert_eq!((p.dressed(), p.game.official[&other].figure), (vec![place], 0x1234), "{:#?}", p.game.log_text);
    p.correct();
}

/// The player walks into a place, or out of it, while an icon is being made again. The game takes longer or not to bring it, and
/// in some of them it comes at the very moment in which the mod looks at all of them: the crown goes on it only once.
#[test]
fn walking_in_while_the_crown_goes_on_does_not_put_it_twice() {
    let (place, other) = (for_sale(), of_a_gang());
    let mut p = Session::working(place);
    p.game.explored = (0..PLACES.len()).collect();
    p.seconds(4.0);
    let at = p.game.player.unwrap();
    for late in 0..16 {
        p.g_mut().owners[other] = 0;
        p.go(at, 0);
        p.seconds(3.0);
        p.g_mut().owners[other] = OURS;
        let left = (0..90).any(|_| { p.frames(1); p.game.official[&other].number.is_none() });
        assert!(left, "{late}: {:#?}", p.game.log_text);
        p.game.official.get_mut(&other).unwrap().due = p.game.frame + 12 + late;
        // Frames of the game are not all of one length: what the mod does by the second falls on any of them.
        for _ in 0..=late {
            p.game.next_frame();
            p.m.update(0.045);
        }
        p.go(at, 321);
        p.seconds(4.0);
        assert!(p.game.errors.is_empty() && p.dressed().contains(&other), "{late}: {:?} {:?}", p.game.errors, p.game.official[&other]);
    }
}

/// The mod loses sight of the icon with the crown, asks for another one, and the game does not take that one away.
#[test]
fn an_icon_that_stays_does_not_get_the_crown_twice() {
    let place = for_sale();
    let mut p = Session::working(place);
    p.game.explored = (0..PLACES.len()).collect();
    p.seconds(4.0);
    assert_eq!(p.dressed(), [place]);
    let o = p.game.official.get_mut(&place).unwrap();
    (o.number, o.due) = (o.number.map(|n| n ^ 3), i32::MAX);
    let wears = o.wears.clone();
    p.seconds(20.0);
    assert_eq!((p.dressed(), &p.game.official[&place].wears), (vec![place], &wears), "{:#?}", p.game.log_text);
    p.correct();
}

/// The game takes the icons away and makes them again wherever there is space: the space of the gang's may get the one of another
/// place.
#[test]
fn the_icon_of_another_place_in_the_same_space_does_not_get_the_crown() {
    let (place, other) = (for_sale(), of_a_gang());
    let mut p = Session::working(place);
    p.game.explored = (0..PLACES.len()).collect();
    p.seconds(4.0);
    assert_eq!(p.dressed(), [place]);
    p.game.moved = [(place, other), (other, place)].into();
    for i in [place, other] {
        let o = p.game.official.get_mut(&i).unwrap();
        (o.number, o.due) = (None, 0);
    }
    p.seconds(8.0);
    assert_eq!((p.dressed(), p.of_the_story().contains(&other)), (vec![place], true), "{:X?} {:#?}", p.game.official, p.game.log_text);
    p.correct();
}

/// The game closes for some days the hideout the player just emptied, and draws a clock on its icon. One of the gang is not
/// closed.
#[test]
fn the_icon_of_the_gang_does_not_have_the_clock_of_a_closed_place() {
    const CLOCK: [u32; 2] = [0x411A_3956, 0x5D1B_27CB];
    let place = for_sale();
    let mut p = Session::working(place);
    p.game.explored = (0..PLACES.len()).collect();
    p.seconds(4.0);
    assert_eq!(p.dressed(), [place]);
    // It closes that one and another, which is not of the gang.
    let other = of_a_gang();
    for i in [place, other] {
        let o = p.game.official.get_mut(&i).unwrap();
        o.wears.extend(CLOCK);
        o.figure = 0x1234;
    }
    p.seconds(3.0);
    assert_eq!(p.dressed(), [place], "{:X?} {:#?}", p.game.official[&place], p.game.log_text);
    assert_eq!((p.game.official[&other].figure, p.game.official[&other].wears.len()), (0x1234, 3), "the others are as the game has them");
    p.correct();
}

/// Some places have more than one interior: each one is emptied when the game has it.
#[test]
fn every_interior_of_a_place_is_emptied() {
    let rooms: Vec<_> = CLUTTER.iter().filter(|c| c.place == 0).collect();
    assert_eq!(rooms.len(), 2);
    let mut p = Session::new();
    p.seconds(1.0);
    p.game.belongings = rooms.iter().flat_map(|c| c.pieces).enumerate().map(|(i, x)| Belonging { id: BELONGINGS + i as u64, model: x.0, pos: x.1, gone: false }).collect();
    let first = rooms[0].pieces.len();
    let gone = |p: &Session| { let [a, b] = [&p.game.belongings[..first], &p.game.belongings[first..]].map(|v| v.iter().filter(|b| b.gone).count()); (a, b) };
    p.game.home = Some((rooms[0].at, 3.0, 700));
    p.settle_at(0);
    p.seconds(3.0);
    assert_eq!(gone(&p), (first, 0), "{:#?}", p.game.log_text);
    p.game.home = Some((rooms[1].at, 3.0, 701));
    p.seconds(3.0);
    assert_eq!(gone(&p), (first, rooms[1].pieces.len()), "{:#?}", p.game.log_text);
    p.g_mut().abandon(0);
    p.seconds(2.0);
    assert_eq!(gone(&p), (0, 0), "{:#?}", p.game.log_text);
    p.correct();
}

/// Who put a keypad there is the only one who takes it off, and who put the first one is the one with the code.
#[test]
fn only_who_put_the_keypad_takes_it_off() {
    let mut p = Session::with_keypad();
    p.game.character = LUCIA;
    p.seconds(0.5);
    assert_eq!(p.options(), [TO_OPEN, KEEP_OPEN], "{:#?}", p.game.log_text);
    // The key alone does nothing.
    p.game.holds = Some(LINE_KEYS[2]);
    p.seconds(2.0);
    p.game.holds = None;
    p.open_on_phone();
    p.page(Screen::Base);
    p.page(Screen::Doors);
    p.page(Screen::Door(0));
    p.choose(|a| *a == Act::RemoveDoor(0));
    p.key(ENTER);
    p.seconds(1.0);
    assert_eq!((p.g().doors.len(), p.g().code), (1, Some(1234)));
    p.put_phone_away();
    // The one who did put it.
    p.game.character = JASON;
    p.seconds(0.5);
    assert_eq!(p.options(), [TO_OPEN, KEEP_OPEN, TAKE_OFF]);
    p.hold_line(TAKE_OFF, 1.4);
    p.seconds(5.0);
    assert!(p.g().doors.is_empty() && p.keypads().is_empty() && p.is_shut(), "{:#?}", p.game.log_text);
    assert!(p.game.options.is_empty() && p.has(TO_FIT));
    // The next first one chooses another code.
    p.press_prompt(TO_FIT);
    p.seconds(4.0);
    assert_eq!((p.m.screen(), p.g().code), (Some(Screen::Keypad(0)), None), "{:#?}", p.game.log_text);
    p.write("0007");
    p.key(ENTER);
    assert_eq!((p.m.screen(), p.g().code), (None, Some(7)));
    p.correct();
}

/// Who leaves the keypad without choosing a code does it later: to keep the door closed there has to be one.
#[test]
fn a_door_is_not_kept_closed_without_a_code() {
    for walks_away in [false, true] {
        let mut p = Session::with_flat();
        p.press_prompt(TO_FIT);
        if walks_away {
            p.go(near(for_sale(), 10.0, -19.0), 0);
            p.seconds(25.0);
            assert_eq!(p.m.screen(), None, "{:#?}", p.game.log_text);
            p.outside();
        } else {
            p.seconds(4.0);
            assert_eq!(p.m.screen(), Some(Screen::Keypad(0)), "{:#?}", p.game.log_text);
            p.key(BACK);
        }
        p.seconds(2.0);
        assert_eq!((p.m.screen(), p.g().code), (None, None));
        assert!(!p.front().locked);
        p.hold_line(KEEP_CLOSED, 1.4);
        assert_eq!(p.m.screen(), Some(Screen::Keypad(0)), "{:#?}", p.game.log_text);
        p.write("4321");
        p.key(ENTER);
        p.seconds(3.0);
        assert!(p.g().code == Some(4321) && p.is_shut() && !p.g().doors[0].open, "{:?} {:#?}", p.front(), p.game.log_text);
        p.correct();
    }
}

#[test]
fn the_third_wrong_code_shocks_the_player() {
    let mut p = Session::with_keypad();
    let key = p.member(Job::Guard, Some(4));
    p.g_mut().follow(0, true);
    p.seconds(20.0);
    // The health before, and after a quarter of 200 less: it never kills.
    for (before, after) in [(200, 150), (150, 100), (30, 10), (8, 8)] {
        p.game.player_health = before;
        p.seconds(1.0);
        let n = p.game.shocks.len();
        // Someone who is after the player and does nothing yet, across the street: of the police, who is not put out of a place.
        let far = p.game.player.map(|[x, y, z]| [x - 25.0, y, z]).unwrap();
        let someone = (before == 200).then(|| p.game.add_person(1234, far, 0.0, false));
        if let Some(h) = someone {
            p.change(h, |x| (x.task, x.holds_fire, x.side) = (Task::Fight(PLAYER), true, 2_761_840_924));
        }
        for wrong in 0..3 {
            assert_eq!((p.game.shocks.len(), p.game.player_health), (n, before), "after {wrong}");
            // Leaving it and coming back does not start over.
            if p.m.screen().is_none() {
                p.press_option(TO_OPEN);
            }
            p.write("9999");
            if wrong == 0 {
                p.key(BACK);
                p.seconds(1.0);
            }
        }
        assert_eq!(p.m.screen(), None);
        p.seconds(1.0);
        assert_eq!((p.game.shocks.len(), p.game.player_health), (n + 1, after), "{:#?}", p.game.log_text);
        // From the keypad to the body.
        let ((from, to), me) = (p.game.shocks[n], p.game.player.unwrap());
        assert!(distance(to, me) < 0.5 && distance(from, me) > 0.6, "{from:?} {to:?} {me:?}");
        p.seconds(3.0);
        assert!(p.is_shut() && p.game.leftovers().is_empty());
        // Nobody of the gang takes it for an attack.
        assert!(!matches!(p.body(key).unwrap().task, Task::Fight(_)), "{:#?}", p.game.log_text);
        if let Some(h) = someone {
            assert!(p.game.people.iter().any(|x| x.id == h && x.task == Task::Fight(PLAYER)), "still after the player");
            assert_eq!(p.log_text("the player was hit"), 0, "{:#?}", p.game.log_text);
            p.game.take_away(h);
        }
    }
    assert_eq!(p.log_text("the player is stunned: true"), 4, "{:#?}", p.game.log_text);
    p.correct();
}

/// The door waits for who goes with the player and is still on the other side; told to stay closed, it does not.
#[test]
fn a_door_told_to_stay_closed_does_not_wait() {
    for told in [false, true] {
        let mut p = Session::with_keypad();
        let key = p.member(Job::Guard, None);
        p.g_mut().follow(0, true);
        p.outside();
        p.seconds(20.0);
        p.g_mut().doors[0].open = true;
        p.game.group_walks = false;
        let id = p.body(key).unwrap().id;
        p.change(id, |x| x.pos = near(for_sale(), 10.0, -7.0));
        p.seconds(1.0);
        p.press_option(TO_OPEN);
        p.seconds(2.7);
        assert!(p.front().open > 0.9, "{:?} {:#?}", p.front(), p.game.log_text);
        if told {
            // As close as it gets without walking into it, which opens it.
            p.go(near(for_sale(), 10.0, -12.8), 0);
            p.hold_line(KEEP_CLOSED, 1.4);
        } else {
            p.g_mut().doors[0].open = false;
            p.seconds(1.4);
        }
        p.seconds(4.0);
        assert_eq!(p.is_shut(), told, "{:?} {:#?}", p.front(), p.game.log_text);
        p.correct();
    }
}

#[test]
fn a_garage_has_the_same_lines_and_opens_for_a_car() {
    let mut p = Session::with_flat();
    p.game.doors.iter_mut().filter(|d| d.number == FRONT).for_each(|d| (d.pos[0], d.width) = (d.pos[0] - 1.5, 4.0));
    p.game.doors.retain(|d| !d.painted);
    p.seconds(1.0);
    p.press_prompt(TO_FIT);
    p.g_mut().code = Some(1234);
    p.seconds(4.0);
    assert!(p.g().doors[0].is_garage() && p.keypads().len() == 2, "{:?} {:#?}", p.g().doors[0], p.game.log_text);
    assert_eq!(p.options().last().map(String::as_str), Some(TAKE_OFF));
    let far = near(for_sale(), 10.0, -40.0);
    p.go(far, 0);
    p.seconds(30.0);
    assert!(p.front().open < 0.01 && !p.front().locked, "{:?}", p.front());
    // Kept open, it goes up for who gets there in a car, and nothing is asked.
    p.drive();
    p.go(near(for_sale(), 10.0, -16.0), 0);
    p.seconds(3.0);
    assert!(p.front().open > 0.9 && p.game.options.is_empty(), "{:?} {:#?}", p.front(), p.game.log_text);
    p.game.player_car = None;
    p.outside();
    p.hold_line(KEEP_CLOSED, 1.4);
    p.seconds(5.0);
    assert!(p.is_shut(), "with the player in front of it, and not under it: {:?}", p.front());
    // Opened by hand, it waits for whoever goes to get the car.
    p.press_option(TO_OPEN);
    p.write("1234");
    p.seconds(3.0);
    p.go(near(for_sale(), 10.0, -30.0), 0);
    p.seconds(12.0);
    assert!(p.front().open > 0.9, "{:?} {:#?}", p.front(), p.game.log_text);
    p.go(far, 0);
    p.seconds(30.0);
    // Kept closed it does not, until the phone says so; and it waits for the car to go through.
    p.drive();
    p.go(near(for_sale(), 10.0, -16.0), 0);
    p.seconds(4.0);
    assert!(p.is_shut(), "{:?}", p.front());
    p.open_on_phone();
    p.page(Screen::Base);
    p.page(Screen::Doors);
    p.page(Screen::Door(0));
    p.choose(|a| *a == Act::OpenDoor(0));
    p.seconds(12.0);
    assert!(p.front().open > 0.9, "{:?}", p.front());
    p.put_phone_away();
    p.go(near(for_sale(), 10.0, -6.0), 0);
    p.seconds(26.0);
    assert!(p.is_shut(), "{:?}", p.front());
    p.correct();
}

/// Seen in the game: the money on the stash was a thing to be picked up, and there was always another one.
#[test]
fn what_leaves_its_place_next_to_the_player_does_not_come_back_forever() {
    let mut p = Session::working(for_sale());
    p.g_mut().stock.material = 90;
    p.go(near(for_sale(), 0.5, 2.5), 0);
    p.seconds(8.0);
    let model = mm3_64(DRUM);
    let all = p.game.objects.iter().filter(|o| o.model == model).count();
    assert!(all > 0);
    let mut taken = 0;
    for _ in 0..12 {
        if let Some(i) = p.game.objects.iter().position(|o| o.model == model && o.vanishes_at == i32::MAX) {
            p.game.objects.remove(i);
            taken += 1;
        }
        p.seconds(7.0);
    }
    assert!((3..=3 + all).contains(&taken), "{taken} of {all}: {:#?}", p.game.log_text);
    assert_eq!((p.count(DRUM), p.log_text("no more of these")), (0, 1), "{:#?}", p.game.log_text);
    // The others are where they were.
    assert!(!p.game.objects.is_empty());
    p.correct();
}

#[test]
fn each_job_has_its_color_on_the_map() {
    let place = for_sale();
    let mut p = Session::working(place);
    let jobs = [Job::Guard, Job::Make, Job::Gather, Job::Sell];
    let keys = jobs.map(|j| p.member(j, None));
    let idle = p.member(Job::Idle, None);
    // Inside the place, where there is no crown over them.
    let at = p.game.player.unwrap();
    p.go(at, 321);
    p.seconds(20.0);
    let mut styles: Vec<u32> = p.workers().iter().map(|w| w.0).collect();
    styles.sort_unstable();
    let mut wanted = jobs.map(style_of).to_vec();
    wanted.sort_unstable();
    assert_eq!(styles, wanted, "who is off duty has none: {:?} {:#?}", p.game.icons, p.game.log_text);
    // Each one where the person is.
    for (key, job) in keys.iter().zip(jobs) {
        let at = p.body(*key).unwrap().pos;
        let mark = p.workers().iter().find(|w| w.0 == style_of(job)).unwrap().1;
        assert!((mark[0] - at[0]).hypot(mark[1] - at[1]) < 2.0, "{job:?}: {mark:?} {at:?}");
    }
    assert!(p.game.icons.iter().filter(|i| is_job(i.style)).all(|i| i.modifier != 0), "far away they leave the small map: {:?}", p.game.icons);
    let said: Vec<&str> = p.game.icons.iter().filter(|i| is_job(i.style)).map(|i| p.words(i)).collect();
    assert!(said.iter().all(|w| w.contains(" · ")), "{said:?}");
    // Another job, another color; whoever goes with the player has the icon of the companions.
    p.g_mut().crew.iter_mut().find(|m| key_of(m) == idle).unwrap().job = Job::Sell;
    p.seconds(3.0);
    assert_eq!(p.workers().iter().filter(|w| w.0 == style_of(Job::Sell)).count(), 2);
    p.g_mut().follow(0, true);
    p.seconds(3.0);
    assert!(p.workers().iter().all(|w| w.0 != style_of(Job::Guard)), "{:?}", p.game.icons);
    p.correct();
}
// Everything at once ----------------------------------------------------------------------------------------------

/// Nobody presses anything, on the keyboard or on any pad.
fn let_go() {
    KEYS.with_borrow_mut(|t| *t = [false; 256]);
    GAME_PAD.set(0);
    BUTTONS.set(BUTTONS.get().map(|_| 0));
}

fn make_chaos(seed: u64, frames: usize) {
    let start = std::time::Instant::now();
    let place = for_sale();
    let mut p = Session::working(place);
    for job in [Job::Guard, Job::Make, Job::Gather, Job::Sell, Job::Idle] {
        p.member(job, Some(3));
    }
    p.g_mut().relations = [-60; 8];
    p.g_mut().stock.guns = [2; 12];
    p.game.wallet = 900_000;
    // The player already knows some of the places, and not always this one.
    p.game.explored = (0..PLACES.len()).filter(|i| (seed >> (i % 11)) & 1 == 0).collect();
    let mut s = seed;
    let mut chance = |n: u64| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s % n
    };
    let home = PLACES[place].pos;
    let spots = [(home, 0), (near(place, 6.0, 3.0), 0), (STREET, 0), (GARAGE, 555), (near(of_a_gang(), 15.0, 0.0), 0), (near(place, 3.0, 2.8), 0), (STORE, STORE_ROOM), (STORE, STORE_ROOM),
        (near(place, 10.0, -13.2), 0), (near(place, 10.0, -13.2), 0), (near(place, 10.0, -10.8), FLAT)];
    p.add_store();
    p.add_flat();
    let buttons = [0x1000, 0x1000, 0x2000, 1, 2, 4, 8, 0x0100, 0x0200, 0x4000, 0x8000];
    let keys = [ENTER, ENTER, ENTER, ENTER, BACK, BOTTOM, BOTTOM, TOP, TAB, 0x51, 0x25, 0x27, 0x20, 0x46, 0x41, 0xDE, 0x31, 0x31, 0x32];
    let mut seen: HashMap<String, usize> = HashMap::new();
    let (mut wars, mut robberies) = (0, 0);
    for q in 0..frames {
        match chance(500) {
            0..=69 => {
                let t = keys[chance(keys.len() as u64) as usize] as usize;
                KEYS.with_borrow_mut(|k| k[t] = !k[t]);
            }
            70..=73 => {
                let (pos, inside) = spots[chance(spots.len() as u64) as usize];
                (p.game.player, p.game.interior) = (Some(pos), inside);
            }
            74..=83 => {
                let n = p.game.dots.len() as u64;
                if n > 0 {
                    let b = &mut p.game.dots[chance(n) as usize];
                    b.complete = !b.complete;
                }
            }
            84..=88 if p.game.phone => p.game.phone = false,
            84..=88 => match chance(3) {
                0 => p.game.open_phone(APP),
                1 => p.game.open_phone(FADED),
                _ => p.game.open_phone_anew(),
            },
            493 => p.game.says_late = !p.game.says_late,
            494 if !p.game.phone => p.game.pages = 3 - p.game.pages,
            89..=110 => p.game.launched = p.game.phone,
            111 | 112 => p.game.known = 0,
            113..=140 => p.game.minutes += chance(90) as i64,
            141 if q % 5 == 0 => p.game.new_world(),
            // VISE loses the phone that is open. Seen in the game: with the app open the arrows never reach the phone, and
            // nobody could follow the highlight if they did.
            490 | 491 => p.game.lost = p.game.phone && !p.game.manner.arrows_leak,
            492 => p.game.wanted = true,
            142 => p.game.refuse_bill = !p.game.refuse_bill,
            143 => p.game.refuse_objects = !p.game.refuse_objects,
            144 if q % 3 == 0 => p.game.refuse_people = !p.game.refuse_people,
            145 => p.game.lag = [2, 7, 60, 200][chance(4) as usize],
            146 => p.game.birth_lag = [3, 15, 40, 170][chance(4) as usize],
            147 => p.game.player = None,
            148 if q % 3 == 0 => p.game.mission = !p.game.mission,
            149 => p.game.player_health = [0, 200][chance(2) as usize],
            150 | 151 => {
                // Someone dies.
                let n = p.game.people.len() as u64;
                if n > 0 {
                    p.game.people[chance(n) as usize].health = 0;
                }
            }
            152 => {
                // The game takes someone away.
                let ids: Vec<u64> = p.game.of_mod().iter().map(|x| x.id).collect();
                if !ids.is_empty() {
                    p.game.take_away(ids[chance(ids.len() as u64) as usize]);
                }
            }
            153 if !p.game.vehicles.is_empty() => {
                let n = p.game.vehicles.len() as u64;
                let i = chance(n) as usize;
                let id = p.game.vehicles[i].id;
                if chance(2) == 0 {
                    drop(p.game.vehicles.remove(i));
                    p.game.player_car.take_if(|c| *c == id);
                    p.game.people.iter_mut().filter(|x| x.seat.is_some_and(|s| s.0 == id)).for_each(|x| x.seat = None);
                } else {
                    p.game.vehicles[i].health = 0
                }
            }
            154 => p.game.no_floor = !p.game.no_floor && chance(3) == 0,
            155 => p.game.in_front = chance(4) != 0,
            156 | 157 => p.game.hidden_until = p.game.frame + [3, 20, 40][chance(3) as usize],
            158 => p.game.other_images = [0, 40, 55, 63][chance(4) as usize],
            159 => p.game.damage = [[0, 0], [20, 5], [5, 60]][chance(3) as usize],
            160 => (p.game.player_shoots, p.game.aimed) = (chance(2) == 0, p.game.people.first().map(|x| x.id)),
            161 => p.game.wallet += 100_000,
            162 | 163 => {
                if let Some(g) = p.m.gang_mut().filter(|g| g.attack.is_none() && g.owners[place] == OURS) {
                    g.attack = Some(Attack { by: (q % 8) as u8, place: place as u8, left: 5, here: false });
                }
            }
            164..=166 if p.m.gang().is_some_and(|g| g.crew.len() < 8) => {
                p.member(Job::ALL[chance(5) as usize], None);
            }
            167 => p.game.chosen = Some(chance(7) as usize).filter(|_| !p.game.answers.is_empty()),
            168 if p.m.gang().is_some_and(|g| g.founded && g.hq.is_none()) => {
                let g = p.g_mut();
                g.settle(Hq { place: place as u8, pos: home });
                let spot = |dx: f32, dy: f32| Some(Spot { x: home[0] + dx, y: home[1] + dy, z: home[2] - 1.0, heading: 0.0 });
                for (thing, at) in [(Thing::Shelf(0), spot(3.0, 4.0)), (Thing::Drums, spot(0.5, 4.0)), (Thing::Bench(0), spot(-6.0, 4.0))] {
                    g.put(thing, at);
                }
            }
            170..=172 if p.game.hand.is_none() && !p.game.phone => {
                p.game.manner = Style {
                    no_object: chance(5) == 0, model: if chance(5) == 0 { 0xCE11 } else { PHONE_MODEL }, lowers: chance(5) as u8, lock_leaks: chance(4) == 0,
                    lookup: chance(4) as usize, other_thing: chance(2) == 0, arrives: [0, 0, 9, 40, 60][chance(5) as usize], screen: MOD_SCREEN, arrows_leak: chance(4) == 0, families: chance(8) as u8,
                };
            }
            169 => {
                let n = p.game.vehicles.len() as u64;
                p.game.player_car = if n > 0 && p.game.player_car.is_none() { Some(p.game.vehicles[chance(n) as usize].id) } else { None };
            }
            183 => p.game.long_gestures = !p.game.long_gestures,
            184 => p.game.no_group = true,
            185 => p.game.group_walks = !p.game.group_walks,
            186 | 187 => p.m.show_the_way(PLACES[chance(PLACES.len() as u64) as usize].pos),
            188 => p.game.takes_destination = [chance(2) == 0, chance(2) == 0],
            189 => p.game.destination = Some(([5000.0, -5000.0, 30.0], false)).filter(|_| chance(2) == 0),
            190 => p.game.other_pictures = [0, 28, 32][chance(3) as usize],
            192..=196 => {
                // Faces whoever is around, or lets go.
                let n = p.game.people.len() as u64;
                p.game.aims = chance(3) != 0;
                p.game.faced = if n > 0 { Some(p.game.people[chance(n) as usize].id) } else { None };
                p.game.faced_by = [FACED, TARGETED, 0][chance(3) as usize];
            }
            197..=201 => {
                let n = p.game.options.len() as u64;
                if n > 0 {
                    p.game.options[chance(n) as usize].pressed = true;
                }
            }
            // A pad that only the game reads, one of XInput, and plugging it in or out.
            210..=225 => GAME_PAD.set(GAME_PAD.get() ^ buttons[chance(buttons.len() as u64) as usize]),
            226..=241 => BUTTONS.set(BUTTONS.get().map(|b| b ^ buttons[chance(buttons.len() as u64) as usize])),
            242 => BUTTONS.set(BUTTONS.get().is_none().then_some(0)),
            // A robbery, with whoever can be in one doing anything.
            243..=247 => {
                p.game.sites = vec![[0x3ECB_FF06, 0x08F4_9701, 1]; chance(4) as usize];
                p.game.sites.iter_mut().for_each(|s| (s[0], s[2]) = (s[0] + chance(2) as u32, [1, 2, 2, 2, 3, 4][chance(6) as usize]));
            }
            248..=255 if p.game.people.iter().filter(|x| !x.of_mod).count() < 12 => {
                let at = [STORE[0] + chance(16) as f32 - 8.0, STORE[1] + chance(16) as f32 - 8.0, STORE[2]];
                p.someone([CLERKS, SECURITY, POLICE, 0x02B8_FA80][chance(4) as usize], at);
            }
            256..=263 => {
                let all: Vec<u64> = p.game.people.iter().filter(|x| !x.of_mod).map(|x| x.id).collect();
                if !all.is_empty() {
                    let (h, what) = (all[chance(all.len() as u64) as usize], chance(5));
                    p.change(h, |x| match what {
                        0 | 1 => (x.surrendered, x.task) = (true, Task::Still),
                        2 | 3 => (x.surrendered, x.task) = (false, Task::Fight(PLAYER)),
                        _ => x.task = Task::Wander,
                    });
                    if what == 4 && chance(3) == 0 {
                        p.game.take_away(h);
                    }
                }
            }
            264..=268 if p.game.objects.iter().filter(|o| o.of_street).count() < 6 => {
                p.pile(chance(4) as usize, [STORE[0] + chance(12) as f32 - 6.0, STORE[1] + chance(12) as f32 - 6.0, STORE[2]]);
            }
            269..=274 => {
                let all: Vec<u64> = p.game.objects.iter().filter(|o| o.of_street).map(|o| o.id).collect();
                if !all.is_empty() {
                    p.move_pile(all[chance(all.len() as u64) as usize], [0.0, 0.2, 0.2]);
                }
            }
            // The key of the prompts goes down and up, somebody holds the player, and a door changes by itself.
            275..=279 => p.game.prompt_down = !p.game.prompt_down,
            282..=287 => p.game.holds = [None, Some(LINE_KEYS[1]), Some(LINE_KEYS[1]), Some(LINE_KEYS[2])][chance(4) as usize],
            // The game gets to know a place, has one of its icons made again, and paints it again near it.
            290 => _ = p.game.explored.insert(chance(40) as usize),
            291 => {
                let i = chance(40) as usize;
                p.game.official.values_mut().skip(i).take(1).for_each(|o| (o.number, o.due) = (None, 0));
            }
            292..=294 => {
                let i = chance(40) as usize;
                p.game.official.values_mut().skip(i).take(1).for_each(|o| o.wears = vec![OF_THE_STORY]);
            }
            // A place changes hands.
            295 => {
                let i = chance(40) as usize;
                if let Some(g) = p.m.gang_mut().filter(|g| g.hq.is_none_or(|h| h.place as usize != i)) {
                    g.owners[i] = if g.owners[i] == OURS { PLACES[i].owner } else { OURS };
                }
            }
            288 => p.game.silent_rings = !p.game.silent_rings,
            289 => p.game.character = [JASON, JASON, LUCIA, 0][chance(4) as usize],
            280 => p.game.held_by = p.game.people.iter().find(|x| !x.of_mod).map(|x| x.id).filter(|_| chance(2) == 0),
            281 => p.game.doors.iter_mut().for_each(|d| d.walls = [2.0, [2.0, 0.0][(q % 2) as usize]]),
            202 => p.game.drops_options = chance(4) == 0,
            203 => p.game.no_way = chance(3) == 0,
            204 => p.game.mute = [GREETS, THANKS, ON_GUARD].into_iter().filter(|_| chance(2) == 0).collect(),
            191 => {
                let n = p.m.gang().map_or(0, |g| g.crew.len() as u64);
                if n > 0 {
                    let (i, yes) = (chance(n) as usize, chance(3) != 0);
                    p.g_mut().follow(i, yes);
                }
            }
            // On purpose: a page chosen at random, and the rest of the mess with it open.
            173..=182 if p.m.menu().screen().is_some() => {
                if let Some(g) = p.m.gang() {
                    let rows = p.m.menu().rows(g).len();
                    let_go();
                    p.frames(12);
                    (0..chance(rows.max(1) as u64)).for_each(|_| p.key(BOTTOM));
                    p.key(ENTER);
                }
            }
            _ => {}
        }
        p.frames(1);
        let name = p.m.screen().map_or("none".into(), |s| format!("{s:?}").split('(').next().unwrap().to_string());
        *seen.entry(name).or_default() += 1;
        *seen.entry("placing".into()).or_default() += p.m.is_placing() as usize;
        wars += p.m.war().is_some() as usize;
        robberies += p.m.is_robbing() as usize;
        let on_phone = p.m.screen().is_some_and(Screen::on_phone);
        let held = p.game.held();
        let tale = |p: &Session| format!("frame {q}, seed {seed}: {:?} {:#?}", p.m.screen(), p.game.log_text.iter().rev().take(14).collect::<Vec<_>>());
        assert!(if on_phone { held == [1; 3] } else { held.iter().all(|n| *n <= 1) && p.stuck < 42 }, "{held:?} {:?} {}", (p.game.phone, p.game.lost, p.game.known, p.game.highlight, p.game.manner.arrows_leak, p.game.in_front, p.game.hand.is_some()), tale(&p));
        assert!(on_phone || p.game.about == 0, "{:?} {}", p.game.leftovers(), tale(&p));
        assert!(p.game.options.len() <= 6 && p.game.clothes.len() <= 40, "{:?} {} {}", p.game.options, p.game.clothes.len(), tale(&p));
        assert!(p.game.wallet >= 0 && p.game.dots.len() <= 7 && p.game.objects.len() <= 80, "{} {} {}", p.game.dots.len(), p.game.objects.len(), tale(&p));
        assert!(p.standing() <= 34, "{} people {:#?} {}", p.standing(), p.game.people.iter().map(|x| (x.id, x.side == PLAYER_SIDE, x.health, x.task)).collect::<Vec<_>>(), tale(&p));
        assert!(p.game.vehicles_made <= 12 && p.game.icons.len() <= 60, "{} {} {}", p.game.vehicles_made, p.game.icons.len(), tale(&p));
        assert!(p.game.errors.is_empty(), "{:#?} {}", p.game.errors, tale(&p));
        if let Some(g) = p.m.gang() {
            // With a shelf still to be placed again, what was on it is kept.
            let room = g.shelves as u32 * PER_SHELF;
            assert!(g.cash >= 0 && g.stock.material <= room && g.goods() <= room && g.crew.len() <= CREW_MAX && g.followers() <= FOLLOWERS && g.rides.len() <= RIDES_MAX, "{g:#?} {}", tale(&p));
            if g.crew.is_empty() && !g.founded {
                // Another save: the gang starts again for the rest of the mess.
                let g = p.g_mut();
                (g.founded, g.cash, g.relations) = (true, 50_000, [-60; 8]);
            }
        }
    }
    println!("seed {seed}: {seen:?}, {wars} frames at war, {robberies} in a robbery, {} deleted, {:.1} s", p.game.erased_count.len(), start.elapsed().as_secs_f32());
    // In the end, standing still at home, what is seen is exactly what the gang has. A phone asked for just before still opens.
    let_go();
    p.seconds(6.0);
    let g = &mut p.game;
    (g.refuse_bill, g.refuse_objects, g.refuse_people, g.phone, g.in_front, g.mission, g.no_floor, g.player_shoots) = (false, false, false, false, true, false, false, false);
    (g.player_health, g.player_car, g.lag, g.birth_lag, g.damage, g.aimed) = (200, None, 7, 15, [0; 2], None);
    (g.aims, g.drops_options, g.no_way, g.prompt_down, g.held_by, g.holds) = (false, false, false, false, None, None);
    if let Some(g) = p.m.gang_mut() {
        (g.attack, g.relations) = (None, [0; 8]);
    }
    p.game.objects.retain(|o| !o.of_street);
    p.game.sites.clear();
    p.go(home, 0);
    for _ in 0..4 {
        if p.m.screen().is_some() || p.m.is_placing() {
            p.key(BACK);
        }
    }
    p.seconds(20.0);
    p.go([home[0] + 400.0, home[1], home[2]], 0);
    p.seconds(100.0);
    p.go(home, 0);
    p.seconds(80.0);
    let wanted = vicecrew::crew::wanted(p.g(), p.g().hq.is_some_and(|h| h.place == place as u8) && (p.g().gate.is_some() || p.g().placed().next().is_some()), &[]);
    let missing: Vec<_> = wanted.iter().filter(|i| p.body(key_of(&p.g().crew[**i])).is_none()).collect();
    assert!(missing.is_empty() && p.standing() == wanted.len(), "seed {seed}: {missing:?} of {wanted:?}, {} in the world {:?} {:#?}", p.standing(), p.game.people.iter().map(|x| (x.id, x.of_mod, x.side == PLAYER_SIDE, x.health, x.task)).collect::<Vec<_>>(), p.game.log_text.iter().rev().take(20).collect::<Vec<_>>());
    let carried = p.game.objects.iter().filter(|o| [mm3_64("prop_am_toolbox_01a"), mm3_64("prop_am_jerrycan_01a")].contains(&o.model)).count();
    // Two gather and two sell. What someone just put down stays on the ground until the game takes it.
    let things: Vec<_> = p.game.objects.iter().filter(|o| [mm3_64("prop_am_toolbox_01a"), mm3_64("prop_am_jerrycan_01a")].contains(&o.model)).map(|o| (o.id, o.pos, o.held_by, o.vanishes_at)).collect();
    if carried > 4 {
        println!("seed {seed}: more than four things: {things:?}");
    }
    assert!(things.iter().filter(|t| t.3 == i32::MAX).count() <= 4, "seed {seed}: {things:?} {:#?}", p.game.log_text.iter().rev().take(20).collect::<Vec<_>>());
    assert_eq!(p.m.props_ready() + carried, p.game.objects.len(), "seed {seed}: extra or missing prop in the world: {:?} {:#?}", p.game.objects.iter().map(|o| (o.id, o.model, o.pos, o.frozen, o.vanishes_at)).collect::<Vec<_>>(), p.game.log_text.iter().rev().take(60).collect::<Vec<_>>());
    assert_eq!(p.game.icons.iter().filter(|i| is_crown(i.style)).count() + p.dressed().len(), p.g().turf(), "seed {seed}: {:?} {:?} {:?} {:#?}", p.dressed(), p.g().owners, p.game.official, p.game.log_text.iter().rev().take(60).collect::<Vec<_>>());
    assert!(p.game.swaps.is_empty() && p.dressed().iter().all(|i| p.g().owners[*i] == OURS), "seed {seed}");
    assert_eq!(p.game.leftovers(), [""; 0], "seed {seed} {:?} {:#?}", p.m.screen(), p.game.log_text.iter().rev().take(14).collect::<Vec<_>>());
    assert!(p.game.panel.is_none() && p.game.objectives.is_empty(), "seed {seed}: left in the game: {:?} {:?} {:?} {:#?}", p.game.panel, p.game.objectives, p.m.war().map(|w| w.left()), p.game.log_text.iter().rev().take(20).collect::<Vec<_>>());
    assert!(p.game.pictures.is_empty(), "seed {seed}: {} pictures of the game still held", p.game.pictures.len());
    p.game.log_text.retain(|r| !r.contains("picture_rgba answered 5") && !r.contains("VISE answered 5"));
    p.correct();
    p.game.leaving = true;
    p.m.shut_down(false);
    p.correct();
}

/// Many seeds, outside the normal set: SEEDS=100..250 cargo test -p vicecrew -- --ignored chaos_long --nocapture
#[test]
#[ignore]
fn chaos_long() {
    let band = std::env::var("SEEDS").unwrap_or("100..160".into());
    let (from, until) = band.split_once("..").unwrap();
    let bad: Vec<u64> = (from.parse().unwrap()..until.parse().unwrap()).map(|s: u64| s * 7919).filter(|s| std::panic::catch_unwind(|| make_chaos(*s, 6_000)).is_err()).collect();
    assert!(bad.is_empty(), "seeds {bad:?}");
}
#[test]
fn chaos_1() {
    (1..=5).for_each(|s| make_chaos(s * 7919, 6_000));
}
#[test]
fn chaos_2() {
    (6..=10).for_each(|s| make_chaos(s * 7919, 6_000));
}
#[test]
fn chaos_3() {
    (11..=15).for_each(|s| make_chaos(s * 7919, 6_000));
}
