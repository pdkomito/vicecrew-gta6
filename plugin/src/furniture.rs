//! What each piece of furniture looks like: what the gang has is seen in it. Everything is made of the game's own models,
//! with the measures taken inside it. Nothing loose: a gun or a pile of money is there for anyone to pick up, and taking one
//! would bring another.

use crate::bridge::V3;
use crate::prompts::distance;
use crate::props::{on_map, Prop};
use vicecrew_core::gang::{Gang, Job, Spot, Thing, PER_SHELF};

const KEYS: &str = "mint_clutter_keys_01a";
/// The height of the hand of who takes a key.
const KEYS_HIGH: f32 = 1.45;
const SAFE: &str = "prop_am_rob_safe_reinforced_large_01a";
const GUNS: &str = "mint_gun_vault_03a";
/// One for each gun: three rows of two at the bottom, and two more on the shelf of the top. In a pile, one goes a little to the
/// front and the next a little to the back: two equal things too close would be taken for each other.
const CASE: &str = "prop_am_guncase_03a";
const CASES: u32 = 8;
const CASE_HIGH: f32 = 0.118;
const VESTS: &str = "prop_am_locker_02a";
/// On the wall, next to the locker. Its own button of the game goes away: see `props.rs`.
pub const FIRST_AID: &str = "prop_am_con_firstaid_03a";
const SHELF: &str = "prop_am_storage_shelf_03b";
/// One for each product, weed, pills and coke: the box, and how far the middle of it is from its origin.
const BOXES: [(&str, f32); 3] = [("prop_am_weed_box_01a", 0.069), ("prop_am_pill_box_01a", -0.005), ("prop_am_coke_box_01d", 0.0)];
/// The height of the board of each product. Full of them, a board shows this much: a shelf that is full looks full.
const BOARDS: [f32; 3] = [1.25, 0.55, 0.90];
const PER_BOARD: u32 = PER_SHELF / 3;
/// How many boxes side by side, and how far apart: the small ones on their own board, and any others.
const SMALL: (u32, f32) = (4, 0.42);
const LARGE: (u32, f32) = (3, 0.58);
/// Below them, one for each half of what the shelf holds.
const TUB: &str = "prop_am_storage_tub_01a";
const TUBS: (u32, f32) = (2, 0.16);
const DRUM: &str = "prop_am_barrel_plastic_02a";
const PER_DRUM: u32 = 30;
const DRUMS: u32 = 8;
const TABLE: &str = "prop_am_table_metal_01a";
const TABLE_TOP: f32 = 0.75;
const LAPTOP: &str = "prop_am_laptop_01a";

/// How much of each product is on this shelf: they fill up one after the other, and the last one has the rest.
fn on_shelf(g: &Gang, shelf: u8) -> [u32; 3] {
    let up: Vec<u8> = g.placed().filter_map(|(t, _)| if let Thing::Shelf(i) = t { Some(i) } else { None }).collect();
    let before = up.iter().filter(|i| **i < shelf).count() as u32;
    let mut skip = before * PER_SHELF;
    let mut room = if before as usize + 1 >= up.len() { u32::MAX } else { PER_SHELF };
    g.stock.goods.map(|n| {
        let gone = n.min(skip);
        let here = (n - gone).min(room);
        (skip, room) = (skip - gone, room - here);
        here
    })
}

/// What each board shows, and how much of it: every product has its own, and the ones without anything take what does not fit
/// on the others.
fn boards(mut goods: [u32; 3]) -> [(usize, u32); 3] {
    let mut show = [0, 1, 2].map(|kind| (kind, goods[kind].min(PER_BOARD)));
    show.iter().for_each(|(kind, n)| goods[*kind] -= n);
    for board in show.iter_mut().filter(|b| b.1 == 0) {
        let most = (0..3).max_by_key(|kind| goods[*kind]).unwrap_or(0);
        *board = (most, goods[most].min(PER_BOARD));
        goods[most] -= board.1;
    }
    show
}

/// The props of a piece. `empty` while it is being placed: only the furniture itself, which follows the player's hand.
pub fn of(g: &Gang, thing: Thing, at: Spot, empty: bool) -> Vec<Prop> {
    let mut v = Vec::new();
    let mut put = |n: u32, model, x: f32, y: f32, z: f32| {
        v.push(Prop { key_hash: (thing.number(), n as u8), model, pos: on_map(at, x, y, z), heading: at.heading, interior: None });
    };
    match thing {
        Thing::Keys => put(0, KEYS, 0.0, 0.0, KEYS_HIGH),
        Thing::Safe => put(0, SAFE, 0.0, 0.0, 0.0),
        Thing::Guns => {
            put(0, GUNS, 0.0, 0.0, 0.0);
            let guns = g.stock.guns.iter().map(|n| *n as u32).sum::<u32>().min(if empty { 0 } else { CASES });
            for i in 0..guns {
                let (x, row) = (if i % 2 == 0 { -0.21 } else { 0.21 }, i / 2);
                let (y, z) = if row < 3 { (if row % 2 == 1 { -0.095 } else { 0.0 }, 0.30 + row as f32 * CASE_HIGH) } else { (0.0, 1.34) };
                put(1 + i, CASE, x, y, z);
            }
        }
        Thing::Gear => {
            put(0, VESTS, 0.0, 0.0, 0.0);
            put(1, FIRST_AID, 0.60, 0.223, 1.54);
        }
        Thing::Shelf(i) => {
            put(0, SHELF, 0.0, 0.0, 0.0);
            let goods = if empty { [0; 3] } else { on_shelf(g, i) };
            let mut row = |first: u32, model, n: u32, apart: f32, z: f32, middle: f32, most: u32| {
                for k in 0..n.min(most) {
                    put(first + k, model, (k as f32 - (most - 1) as f32 / 2.0) * apart + middle, -0.33, z);
                }
            };
            for (board, (kind, n)) in boards(goods).into_iter().enumerate() {
                let (most, apart) = if (board, kind) == (0, 0) { SMALL } else { LARGE };
                let (model, middle) = BOXES[kind];
                row(10 + 12 * kind as u32 + 4 * board as u32, model, n.div_ceil(PER_BOARD.div_ceil(most)), apart, BOARDS[board], middle, most);
            }
            row(50, TUB, goods.iter().sum::<u32>().div_ceil(PER_SHELF / TUBS.0), 0.9, TUBS.1, 0.0, TUBS.0);
        }
        // From the middle to the sides, and then in front.
        Thing::Drums => {
            for i in 0..g.stock.material.div_ceil(PER_DRUM).clamp(1, DRUMS) {
                put(i, DRUM, [-0.24, 0.24, -0.72, 0.72][i as usize % 4], -0.22 - (i / 4) as f32 * 0.44, 0.0);
            }
        }
        Thing::Bench(i) => {
            put(0, TABLE, 0.0, 0.0, 0.0);
            if !empty && i == 0 {
                put(1, LAPTOP, 0.40, -0.35, TABLE_TOP);
            }
            if !empty && g.goods() > 0 {
                let kind = g.makes as usize % BOXES.len();
                put(2 + kind as u32, BOXES[kind].0, -0.40, -0.38, TABLE_TOP);
            }
        }
    }
    v
}

/// Where the button of a piece goes: in front of it, at the height of the hand.
pub fn button(thing: Thing, at: Spot) -> V3 {
    let (y, z) = match thing {
        Thing::Keys => (-0.12, 1.42),
        Thing::Safe => (-0.55, 1.0),
        Thing::Guns => (-0.34, 1.1),
        Thing::Gear => (-0.36, 1.1),
        Thing::Shelf(_) => (-0.74, 1.1),
        Thing::Drums => (-0.66, 0.95),
        Thing::Bench(_) => (-0.80, 1.0),
    };
    on_map(at, 0.0, y, z)
}

/// Where the number `i` of a job stands, two at each piece, and where they face. The height is the middle of the body.
pub fn at_work(g: &Gang, job: Job, i: usize) -> Option<(V3, f32)> {
    let (at, y) = match job {
        Job::Make => (g.benches_up().nth(i / 2)?, -1.10),
        Job::Gather => (g.spot(Thing::Drums)?, -1.45),
        Job::Sell => (g.shelves_up().nth(i % g.shelves_up().count().max(1))?, -1.25),
        _ => return None,
    };
    Some((on_map(at, if i % 2 == 0 { -0.45 } else { 0.45 }, y, 1.0), at.heading))
}

/// How far someone is from the place where a piece is used. It is as far from the wall for all of them, or a deep one would
/// always be closer than the key rack next to it.
pub fn away(thing: Thing, at: Spot, from: V3) -> f32 {
    distance(on_map(at, 0.0, thing.size()[2] - 0.9, 1.0), from)
}
/// The piece someone is at, and how far.
pub fn closest(g: &Gang, to: V3) -> Option<(Thing, f32)> {
    g.placed().map(|(t, s)| (t, away(t, s, to))).min_by(|a, b| a.1.total_cmp(&b.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Spot = Spot { x: 100.0, y: -50.0, z: 7.0, heading: 0.7 };
    fn count(v: &[Prop], model: &str) -> usize {
        v.iter().filter(|p| p.model == model).count()
    }
    /// Everything there can be, in a row.
    fn furnished() -> Gang {
        let mut g = Gang::new(1);
        (g.shelves, g.benches) = (4, 2);
        let mut at = AT;
        let mut last = Thing::Keys;
        for t in Thing::ALL {
            at = if t == last { at } else { last.beside(at, t) };
            g.put(t, Some(at));
            last = t;
        }
        g
    }
    fn everything(g: &Gang) -> Vec<Prop> {
        g.placed().flat_map(|(t, s)| of(g, t, s, false)).collect()
    }

    #[test]
    fn what_there_is_shows_up_in_its_own_piece() {
        let mut g = furnished();
        g.stock = Default::default();
        assert_eq!(everything(&g).len(), 13, "only the furniture, the box of first aid and the laptop: {:?}", everything(&g));
        g.stock.material = 31;
        assert_eq!(count(&everything(&g), DRUM), 2);
        (g.stock.guns[2], g.stock.guns[9]) = (3, 1);
        assert_eq!(count(&of(&g, Thing::Guns, AT, false), CASE), 4);
        g.stock.goods = [1, 21, 0];
        let v = of(&g, Thing::Shelf(0), AT, false);
        assert_eq!((BOXES.map(|b| count(&v, b.0)), count(&v, TUB)), ([1, 4, 0], 1), "one unit already shows");
        // Each shelf has what fits in it, and the next one has the rest.
        g.stock.goods = [100, 20, 30];
        let boxes = |i: u8| BOXES.map(|b| count(&of(&g, Thing::Shelf(i), AT, false), b.0));
        assert_eq!([boxes(0), boxes(1), boxes(2), boxes(3)], [[10, 0, 0], [7, 3, 0], [0, 0, 5], [0, 0, 0]]);
        // The first one is gone: the others take what it had.
        g.put(Thing::Shelf(0), None);
        assert_eq!(BOXES.map(|b| count(&of(&g, Thing::Shelf(1), AT, false), b.0)), [10, 0, 0]);
        // Full of everything, or of one thing, no board is empty.
        for goods in [[30, 15, 15], [60, 0, 0], [0, 60, 0], [0, 30, 30], [20, 0, 40]] {
            let (v, all) = (boards(goods), goods.iter().sum::<u32>());
            assert!(v.iter().all(|b| b.1 >= 10) && v.iter().map(|b| b.1).sum::<u32>() + 10 >= all, "{goods:?} {v:?}");
            assert!((0..3).all(|k| (goods[k] > 0) == v.iter().any(|b| b.0 == k)), "{goods:?} {v:?}");
        }
        for t in Thing::ALL.into_iter().filter(|t| *t != Thing::Drums) {
            assert!(of(&g, t, AT, true).len() <= 2, "being placed, only the furniture");
        }
    }

    /// Two equal props at the same place would be taken for each other, and one key for two would lose one of them.
    #[test]
    fn no_two_props_get_mixed_up() {
        let mut g = furnished();
        (g.cash, g.stock.material, g.stock.goods, g.stock.guns) = (1_000_000, 240, [80, 80, 80], [3; 12]);
        let v = everything(&g);
        assert!(v.len() <= 80, "too many props: {}", v.len());
        for (i, a) in v.iter().enumerate() {
            assert!(!a.model.contains("cash") && !a.model.starts_with("w_"), "{a:?} would be there for anyone to pick up, and there would always be more");
            for b in &v[..i] {
                assert_ne!(a.key_hash, b.key_hash, "{a:?}");
                assert!(a.model != b.model || distance(a.pos, b.pos) > 0.145, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn the_button_is_in_front_and_within_reach() {
        for t in Thing::ALL {
            let b = button(t, AT);
            let ahead = (b[0] - AT.x) * AT.heading.sin() - (b[1] - AT.y) * AT.heading.cos();
            assert!(ahead > 0.1 && ahead < t.size()[3] + 0.2, "{t:?}: {ahead} m to the front");
            assert!((0.9..1.5).contains(&(b[2] - AT.z)), "{t:?}");
        }
        let g = furnished();
        for (t, s) in g.placed() {
            assert_eq!(closest(&g, on_map(s, 0.0, -1.2, 1.0)).map(|c| c.0), Some(t), "the one the player is at");
        }
    }

    #[test]
    fn who_works_does_not_step_on_the_things() {
        let g = furnished();
        let all: Vec<V3> = [(Job::Make, 4), (Job::Gather, 2), (Job::Sell, 2)].into_iter().flat_map(|(job, n)| (0..n).map(move |i| (job, i)))
            .map(|(job, i)| at_work(&g, job, i).unwrap().0).collect();
        for (i, p) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|q| distance(*p, *q) > 0.8), "two people at the same place");
            for (t, s) in g.placed() {
                let (sin, cos) = s.heading.sin_cos();
                let (dx, dy) = (p[0] - s.x, p[1] - s.y);
                let (x, y) = (dx * cos + dy * sin, dy * cos - dx * sin);
                let [left, right, _, front] = t.size();
                assert!(x < -left || x > right || y < -front - 0.25, "someone stands on {t:?}: {x}, {y}");
            }
        }
        assert_eq!(at_work(&Gang::new(1), Job::Make, 0), None);
        // Facing the piece: walking forward gets to it.
        let (p, turn) = at_work(&g, Job::Gather, 0).unwrap();
        let s = g.spot(Thing::Drums).unwrap();
        let ahead = [p[0] - turn.sin() * 1.45, p[1] + turn.cos() * 1.45, p[2]];
        assert!(distance(ahead, on_map(s, -0.45, 0.0, 1.0)) < 0.01);
    }
}
