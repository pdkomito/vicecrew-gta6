//! The keypad next to a door of the headquarters: its keys, where each one is on the model the game has for it, and what
//! the player writes on it. The camera is right in front of it, so a place on the model is a place on the screen.

use crate::gang::{Gang, CODE_LENGTH};
use crate::menu::Button;

/// Meters from the camera to the wall the keypad is on, its opening from top to bottom in degrees, and the height it looks
/// at, from the origin of the model.
pub const CAMERA: (f32, f32, f32) = (0.46, 40.0, 1.269);
/// The middle of the body of the keypad, this far to the right of the origin of its model.
pub const MIDDLE: f32 = -0.0101;
/// How far out of the wall the keys and the display are.
const KEYS_OUT: f32 = 0.0294;
const DISPLAY_OUT: f32 = 0.0425;

/// The keys: the ten digits, the one with a star and the one with a hash.
pub const ERASE: u8 = 10;
pub const ENTER: u8 = 11;
/// The columns and the lines of the keys, in meters from the origin of the model, all of it measured on the model.
const COLUMNS: [f32; 3] = [-0.0451, -0.0230, -0.0012];
const LINES: [f32; 4] = [1.2889, 1.2685, 1.2479, 1.2275];
/// The side of a key; the middle, the width and the height of the display.
const KEY: f32 = 0.0148;
const DISPLAY: [f32; 4] = [-0.0220, 1.3336, 0.0780, 0.0161];

fn place(key: u8) -> (usize, usize) {
    match key {
        ERASE => (3, 0),
        0 => (3, 1),
        ENTER => (3, 2),
        d => ((d as usize - 1) / 3, (d as usize - 1) % 3),
    }
}
fn at(line: usize, column: usize) -> u8 {
    match (line, column) {
        (3, 0) => ERASE,
        (3, 1) => 0,
        (3, _) => ENTER,
        (l, c) => (l * 3 + c + 1) as u8,
    }
}

/// A box this far out of the wall, on the screen, in parts of its height counted from the middle of it: left, top, width
/// and height.
fn on_screen(x: f32, z: f32, w: f32, h: f32, out: f32) -> [f32; 4] {
    let (away, opening, up) = CAMERA;
    let per_meter = 0.5 / ((away - out) * (opening / 2.0).to_radians().tan());
    [(x - MIDDLE - w / 2.0) * per_meter, (up - z - h / 2.0) * per_meter, w * per_meter, h * per_meter]
}
pub fn key_box(key: u8) -> [f32; 4] {
    let (line, column) = place(key);
    on_screen(COLUMNS[column], LINES[line], KEY, KEY, KEYS_OUT)
}
pub fn display_box() -> [f32; 4] {
    let [x, z, w, h] = DISPLAY;
    on_screen(x, z, w, h, DISPLAY_OUT)
}

/// What the code is typed for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Then {
    /// The door opens for the player.
    #[default]
    Pass,
    /// From now on anyone goes through.
    KeepOpen,
    /// From now on it locks when it closes.
    KeepClosed,
    /// Only to choose it: the first keypad was just put there.
    Choose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tried {
    /// There is nothing to try yet.
    Short,
    Wrong,
    /// The first code: it is the one of the gang from now on.
    Chosen,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keypad {
    pub digits: String,
    /// The highlighted key.
    pub key: u8,
    pub then: Then,
}

impl Keypad {
    pub fn new(then: Then) -> Self {
        Keypad { digits: String::new(), key: 5, then }
    }

    pub fn walk(&mut self, b: Button) {
        let (line, column) = place(self.key);
        self.key = match b {
            Button::Up => at((line + 3) % 4, column),
            Button::Down => at((line + 1) % 4, column),
            Button::Left => at(line, (column + 2) % 3),
            Button::Right => at(line, (column + 1) % 3),
            _ => return,
        }
    }

    /// One more digit. True when it is the last one.
    pub fn write(&mut self, digit: u8) -> bool {
        if self.digits.len() < CODE_LENGTH {
            self.digits.push((b'0' + digit.min(9)) as char);
        }
        self.digits.len() == CODE_LENGTH
    }

    /// What is written goes to the lock.
    pub fn enter(&mut self, g: &mut Gang) -> Tried {
        let Some(code) = self.digits.parse::<u16>().ok().filter(|_| self.digits.len() == CODE_LENGTH) else { return Tried::Short };
        match g.code {
            None => {
                g.code = Some(code);
                Tried::Chosen
            }
            Some(right) if right == code => Tried::Right,
            Some(_) => {
                (self.digits, self.key) = (String::new(), 5);
                Tried::Wrong
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_arrows_reach_every_key() {
        use Button::*;
        let from = |key: u8, b: Button| {
            let mut k = Keypad { key, ..Keypad::default() };
            k.walk(b);
            k.key
        };
        let mut seen = BTreeSet::from([5]);
        for _ in 0..6 {
            for key in seen.clone() {
                seen.extend([Up, Down, Left, Right].map(|b| from(key, b)));
            }
        }
        assert_eq!(seen, (0..=ENTER).collect());
        for (key, b, to) in [(7, Down, ERASE), (8, Down, 0), (9, Down, ENTER), (0, Up, 8), (6, Right, 4), (0, Right, ENTER), (0, Left, ERASE), (ENTER, Right, ERASE), (1, Up, ERASE), (3, Up, ENTER)] {
            assert_eq!(from(key, b), to, "{key} {b:?}");
        }
        // Going one way and back ends on the same key.
        assert!((0..=ENTER).all(|k| from(from(k, Right), Left) == k && from(from(k, Up), Down) == k));
    }

    #[test]
    fn the_keys_are_apart_from_each_other_and_from_the_display() {
        let boxes: Vec<[f32; 4]> = (0..=ENTER).map(key_box).chain([display_box()]).collect();
        for (i, a) in boxes.iter().enumerate() {
            assert!(a[1].abs() < 0.5 && a[1] + a[3] < 0.5, "{i} is on the screen: {a:?}");
            for b in &boxes[..i] {
                assert!(a[0] >= b[0] + b[2] || b[0] >= a[0] + a[2] || a[1] >= b[1] + b[3] || b[1] >= a[1] + a[3], "{a:?} covers {b:?}");
            }
        }
        // The first line of keys is under the display, and 1 is at the left of 2.
        assert!(key_box(1)[1] > display_box()[1] && key_box(1)[0] < key_box(2)[0] && key_box(1)[1] < key_box(4)[1]);
        // The body goes from 1.1884 to 1.3496: a little more than half of the screen, with room for the words around it.
        let [_, top, _, h] = on_screen(MIDDLE, 1.269, 0.1162, 0.1612, DISPLAY_OUT);
        assert!((0.5..0.56).contains(&h) && (top + h / 2.0).abs() < 0.001, "{top} {h}");
    }

    #[test]
    fn the_first_code_is_chosen_and_after_it_only_the_right_one_opens() {
        let mut g = Gang::new(1);
        let mut k = Keypad::new(Then::Pass);
        let write = |k: &mut Keypad, text: &str| text.bytes().map(|b| k.write(b - b'0')).last().unwrap();
        assert!(!write(&mut k, "007"));
        assert_eq!((k.enter(&mut g), g.code), (Tried::Short, None));
        assert!(write(&mut k, "4") && write(&mut k, "9"), "the fifth digit is not written");
        assert_eq!(k.digits, "0074");
        assert_eq!((k.enter(&mut g), g.code), (Tried::Chosen, Some(74)));
        let mut k = Keypad::new(Then::KeepOpen);
        write(&mut k, "7400");
        assert_eq!((k.enter(&mut g), k.digits.as_str()), (Tried::Wrong, ""));
        write(&mut k, "0074");
        assert_eq!((k.enter(&mut g), g.code), (Tried::Right, Some(74)));
    }
}
