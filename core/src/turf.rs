//! The ground of each place: the shape the game itself draws on the map for it. What the gang does at a place is only done
//! there. The few places the game has no shape for have a circle around where their guards stand.

use crate::atlas::GROUNDS;
use crate::data::OURS;
use crate::gang::{Gang, Spot, Thing};
use crate::places::PLACES;
use std::sync::OnceLock;

/// Meters from the point of the game where a guard still counts: farther ones are of the place next door.
const SAME_PLACE: f32 = 50.0;
/// Meters around the shape of the game that still count: the sidewalk, and who guards the door.
pub const AROUND: f32 = 10.0;
/// Beyond this many meters the way to the shape does not have to be exact.
const FAR: f32 = 80.0;
/// Meters beyond the last guard, and the smallest and the largest radius.
const MARGIN: f32 = 10.0;
const SMALLEST: f32 = 30.0;
const LARGEST: f32 = 55.0;
/// The places without guards.
const PLAIN: f32 = 35.0;
/// The floor of the places where the game has no guard close enough to tell: people and vehicles seen around them.
const FLOORS: [(usize, f32); 6] = [(19, 4.0), (20, 2.3), (23, 3.3), (30, 2.0), (36, 11.7), (38, 4.6)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    /// The height is the one of the floor.
    pub center: [f32; 3],
    /// Everything of it is within this many meters of the middle.
    pub radius: f32,
    /// Empty for a circle.
    shape: &'static [[f32; 2]],
}

impl Area {
    /// Meters to the edge, on the map: negative inside.
    pub fn edge(&self, p: [f32; 3]) -> f32 {
        let circle = (self.center[0] - p[0]).hypot(self.center[1] - p[1]) - self.radius;
        if self.shape.is_empty() || circle > FAR { circle } else { away(self.shape, [p[0], p[1]]) - AROUND }
    }
    pub fn holds(&self, p: [f32; 3]) -> bool {
        self.edge(p) <= 0.0
    }
}

/// Meters from the shape: negative inside.
fn away(shape: &[[f32; 2]], p: [f32; 2]) -> f32 {
    let (mut inside, mut least) = (false, f32::MAX);
    let mut a = shape[shape.len() - 1];
    for &b in shape {
        let (side, to) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
        if (a[1] > p[1]) != (b[1] > p[1]) && to[0] < side[0] * to[1] / side[1] {
            inside = !inside;
        }
        let along = ((to[0] * side[0] + to[1] * side[1]) / (side[0] * side[0] + side[1] * side[1]).max(1e-6)).clamp(0.0, 1.0);
        least = least.min((to[0] - side[0] * along).hypot(to[1] - side[1] * along));
        a = b;
    }
    if inside { -least } else { least }
}

fn measure(i: usize) -> Area {
    let p = &PLACES[i];
    let flat = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let middle = [p.pos[0], p.pos[1]];
    let mut points: Vec<[f32; 2]> = p.posts.iter().map(|q| [q[0], q[1]]).filter(|q| flat(*q, middle) < SAME_PLACE).collect();
    let floor = FLOORS.iter().find(|(n, _)| *n == i).map(|(_, z)| *z).unwrap_or_else(|| {
        let mut heights: Vec<f32> = p.posts.iter().map(|q| q[2] - 1.0).collect();
        heights.sort_by(f32::total_cmp);
        heights.get(heights.len() / 2).copied().unwrap_or(p.pos[2])
    });
    let shape = GROUNDS[i];
    if !shape.is_empty() {
        points = shape.to_vec();
    } else if points.is_empty() {
        return Area { center: [middle[0], middle[1], floor], radius: PLAIN, shape };
    } else {
        points.push(middle);
    }
    // The smallest circle around all of them: always a step, each time shorter, towards the farthest one.
    let mut c = middle;
    let farthest = |c: [f32; 2]| points.iter().copied().max_by(|a, b| flat(*a, c).total_cmp(&flat(*b, c))).unwrap_or(c);
    for n in 1..400 {
        let to = farthest(c);
        let step = 1.0 / (n + 1) as f32;
        c = [c[0] + (to[0] - c[0]) * step, c[1] + (to[1] - c[1]) * step];
    }
    let radius = flat(farthest(c), c);
    Area { center: [c[0], c[1], floor], radius: if shape.is_empty() { (radius + MARGIN).clamp(SMALLEST, LARGEST) } else { radius + AROUND }, shape }
}

pub fn of_place(i: u8) -> Area {
    static ALL: OnceLock<Vec<Area>> = OnceLock::new();
    ALL.get_or_init(|| (0..PLACES.len()).map(measure).collect())[i as usize % PLACES.len()]
}

/// Where the icon of the place goes: at its point, by the door and not on the roof.
pub fn door(i: u8) -> [f32; 3] {
    let p = PLACES[i as usize].pos;
    [p[0], p[1], of_place(i).center[2] + 1.0]
}

/// The ground of the headquarters.
pub fn of_hq(g: &Gang) -> Option<Area> {
    g.hq.map(|h| of_place(h.place))
}

/// The place of the gang on whose ground something is.
pub fn at(g: &Gang, p: [f32; 3]) -> Option<usize> {
    (0..PLACES.len()).find(|i| g.owners[*i] == OURS && of_place(*i as u8).holds(p))
}

/// The place of the gang whose rooms someone is in. The game tells which room it is, and 0 on the street.
pub fn rooms(g: &Gang, p: [f32; 3], room: i32) -> Option<usize> {
    at(g, p).filter(|_| room != 0)
}

/// Inside the headquarters or any other place of the gang.
pub fn is_ours(g: &Gang, p: [f32; 3]) -> bool {
    of_hq(g).is_some_and(|a| a.holds(p)) || at(g, p).is_some()
}

/// What of the headquarters is outside its ground has to be placed again, and no keypad stays on a door that is not of the
/// gang. The names of what was taken back.
pub fn tidy(g: &mut Gang) -> Vec<&'static str> {
    let area = of_hq(g);
    let out = |s: &Option<Spot>| s.is_some_and(|s| !area.is_some_and(|a| a.holds([s.x, s.y, s.z])));
    let mut taken = Vec::new();
    let names = Thing::ALL.map(|t| match t {
        Thing::Keys => "key rack",
        Thing::Safe => "safe",
        Thing::Guns => "gun locker",
        Thing::Gear => "vest locker",
        Thing::Shelf(_) => "shelf",
        Thing::Drums => "drums",
        Thing::Bench(_) => "workbench",
    });
    for (name, spot) in names.into_iter().zip(&mut g.things).chain([("guards", &mut g.gate)]) {
        if out(spot) {
            *spot = None;
            taken.push(name);
        }
    }
    let doors = std::mem::take(&mut g.doors);
    let had = doors.len();
    g.doors = doors.into_iter().filter(|d| is_ours(g, d.pos)).collect();
    // One that was written twice: the first is the one that worked.
    let mut seen = Vec::new();
    g.doors.retain(|d| !seen.contains(&d.id) && { seen.push(d.id); true });
    if g.doors.len() < had {
        taken.push("keypad");
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gang::{Door, Hq};

    #[test]
    fn every_place_has_a_ground_of_its_own() {
        for i in 0..40u8 {
            let (a, p) = (of_place(i), &PLACES[i as usize]);
            assert!(a.radius >= 20.0 && (a.radius <= LARGEST || !a.shape.is_empty()), "{}: {a:?}", p.name);
            assert!(a.edge(p.pos) < -4.0, "{}: the point of the game is inside: {a:?}", p.name);
            assert!(a.center[2] < p.pos[2] + 2.0 && a.center[2] > p.pos[2] - 24.0, "{}: {a:?}", p.name);
            let guards = p.posts.iter().filter(|q| (q[0] - p.pos[0]).hypot(q[1] - p.pos[1]) < 20.0);
            assert!(guards.clone().all(|q| a.holds(*q)), "{}: the closest guards are inside: {a:?}", p.name);
            for j in 0..i {
                let b = of_place(j);
                assert!(!b.shape.iter().any(|q| a.holds([q[0], q[1], 0.0])) && !b.holds(a.center) && !a.holds(b.center), "{} and {} share ground", p.name, PLACES[j as usize].name);
            }
        }
    }

    #[test]
    fn the_ground_is_the_one_the_map_shows() {
        assert_eq!((0..40).filter(|i| GROUNDS[*i].is_empty()).count(), 6);
        for i in 0..40u8 {
            let a = of_place(i);
            let Some(first) = a.shape.first() else { continue };
            // On the line of the map it is the margin that is left, and the way out is even everywhere.
            assert!((a.edge([first[0], first[1], 0.0]) + AROUND).abs() < 0.01, "{}", PLACES[i as usize].name);
            assert!(a.shape.iter().all(|q| (q[0] - a.center[0]).hypot(q[1] - a.center[1]) <= a.radius), "{}", PLACES[i as usize].name);
            for far in [1.0, 40.0, FAR - 1.0, FAR + 1.0, 500.0] {
                let p = [a.center[0] + a.radius + far, a.center[1], 0.0];
                assert!(!a.holds(p) && a.edge(p) >= far - 0.01, "{}: {far}", PLACES[i as usize].name);
            }
        }
        // A square, to check the count by hand.
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        for (p, far) in [([5.0, 5.0], -5.0), ([9.0, 5.0], -1.0), ([13.0, 5.0], 3.0), ([13.0, 14.0], 5.0), ([5.0, -2.0], 2.0)] {
            assert!((away(&square, p) - far).abs() < 0.001, "{p:?}");
        }
    }

    #[test]
    fn the_door_is_on_the_floor_and_not_on_the_roof() {
        // Sound4Sond: the point of the game is 10 m high, and people walk at 2.4.
        assert!((door(16)[2] - 3.4).abs() < 0.3, "{:?}", door(16));
        assert_eq!(door(16)[..2], PLACES[16].pos[..2]);
    }

    #[test]
    fn what_was_left_outside_has_to_be_placed_again() {
        let mut g = Gang::new(3);
        g.owners[16] = OURS;
        g.settle(Hq { place: 16, pos: PLACES[16].pos });
        let c = of_place(16).center;
        let at = |away: f32| Some(Spot { x: c[0] + away, y: c[1], z: c[2], heading: 0.0 });
        g.put(Thing::Drums, at(84.0));
        g.put(Thing::Bench(0), at(5.0));
        g.doors = [84.0, 5.0].map(|x| Door { id: x as u64, pos: [c[0] + x, c[1], c[2]], heading: 0.0, width: 1.1, open: false, faces_out: true, was_free: false, by: 0 }).into();
        assert_eq!(tidy(&mut g), ["drums", "keypad"]);
        assert!(g.spot(Thing::Drums).is_none() && g.spot(Thing::Bench(0)).is_some() && g.doors.len() == 1);
        assert!(tidy(&mut g).is_empty());
        // The same door does not take a second keypad, and one written twice is only one.
        let (first, mut again) = (g.doors[0].clone(), g.doors[0].clone());
        (again.open, again.by) = (true, 9);
        assert!(!g.fit(again.clone()) && g.doors == [first.clone()]);
        g.doors.push(again);
        assert_eq!(tidy(&mut g), ["keypad"]);
        assert_eq!(g.doors, [first]);
        assert!(is_ours(&g, c) && !is_ours(&g, [c[0] + 84.0, c[1], c[2]]));
        assert!(!is_ours(&g, of_place(3).center), "of another gang");
    }

    #[test]
    fn a_door_that_slides_up_is_known_wherever_it_stopped() {
        use crate::ways::{at, under, Way};
        let up = |z: f32| [-1433.91, -1348.40, 3.01 + z];
        assert!(matches!(at(up(0.0)), Some(Way::Street(Some(_)))) && at(up(3.2)).is_none());
        assert_eq!((under(up(0.0)), under(up(3.2))), (at(up(0.0)), at(up(0.0))));
        assert_eq!((under(up(6.0)), under(up(-1.0))), (None, None));
    }
}
