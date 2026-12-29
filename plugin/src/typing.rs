//! The name of the gang typed on the real keyboard, with the accents of the player's keyboard.

use crate::bridge::Bridge;

const ERASE: u8 = 0x08;
const SPACE: u8 = 0x20;
const SHIFT: u8 = 0x10;
/// With one of these pressed, the letter is a shortcut for something, except with AltGr, which writes letters too.
const SHORTCUTS: [u8; 2] = [0x11, 0x12];
const ALT_GR: u8 = 0xA5;
/// Seconds until erasing repeats, and between one time and the next.
const REPEAT: (f64, f64) = (0.4, 0.06);

/// The keys that write: numbers, letters, the numeric keypad and the sign keys, which change from one keyboard to
/// another.
fn writes(t: u8) -> bool {
    matches!(t, 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x69 | 0x6D | 0x6E | 0xBA..=0xC1 | 0xDB..=0xDF | 0xE2)
}

/// With the page of the name open, these keys are text and not menu buttons. Space is only text for someone who is
/// typing: for someone moving with the arrows, it presses the highlighted key.
pub fn is_text(t: u8, is_typing: bool) -> bool {
    writes(t) || t == ERASE || t == SPACE && is_typing
}

fn with_accent(accent: char, c: char) -> char {
    let (from, to) = match accent {
        '´' | '\'' => ("aeiouycsnzAEIOUYCSNZ", "áéíóúýçśńźÁÉÍÓÚÝÇŚŃŹ"),
        '`' => ("aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        '~' => ("aonAON", "ãõñÃÕÑ"),
        '^' => ("aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        '¨' => ("aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        _ => return c,
    };
    from.chars().position(|d| d == c).and_then(|i| to.chars().nth(i)).unwrap_or(c)
}

#[derive(Default)]
pub struct Typing {
    /// The player is typing, not moving with the arrows.
    pub is_typing: bool,
    before: Vec<u8>,
    accent: Option<char>,
    repeat_at: f64,
    /// Already saw the keys that were down when the page opened: those do not write.
    started: bool,
}

impl Typing {
    /// Every frame with the page open: the new letters, and empty to erase the last one.
    pub fn update(&mut self, p: &Bridge, now: f64) -> Vec<Option<char>> {
        let key = p.outside.key;
        let mut output = Vec::new();
        if !(p.outside.in_front)() {
            self.started = false;
            return output;
        }
        let lows: Vec<u8> = (0..=0xFE).filter(|t| (writes(*t) || [ERASE, SPACE].contains(t)) && key(*t)).collect();
        let before = std::mem::replace(&mut self.before, lows);
        if !std::mem::replace(&mut self.started, true) {
            self.repeat_at = now + REPEAT.0;
            return output;
        }
        let alt_gr = key(ALT_GR) && key(SHORTCUTS[0]);
        if !alt_gr && SHORTCUTS.iter().any(|t| key(*t)) {
            return output;
        }
        for &t in &self.before {
            let new = !before.contains(&t);
            match t {
                ERASE if new || now >= self.repeat_at => {
                    self.repeat_at = now + if new { REPEAT.0 } else { REPEAT.1 };
                    // Erasing right after a loose accent only gives up on it.
                    if self.accent.take().is_none() {
                        output.push(None);
                    }
                }
                SPACE if new && self.is_typing => {
                    self.accent = None;
                    output.push(Some(' '));
                }
                _ if new && writes(t) => match (p.outside.letter)(t, key(SHIFT), alt_gr) {
                    Some((accent, true)) => self.accent = Some(accent),
                    Some((c, false)) => output.push(Some(self.accent.take().map_or(c, |a| with_accent(a, c)))),
                    None => {}
                },
                _ => {}
            }
        }
        self.is_typing |= !output.is_empty();
        output
    }
}

/// The digits of the real keyboard, for a keypad: the line of numbers and the numeric keypad.
#[derive(Default)]
pub struct Digits {
    before: u16,
    /// Already saw the ones that were down when it opened: those do not write.
    started: bool,
}

impl Digits {
    /// Every frame with the keypad open: the digit just pressed.
    pub fn update(&mut self, p: &Bridge) -> Option<u8> {
        let key = p.outside.key;
        if !(p.outside.in_front)() {
            self.started = false;
            return None;
        }
        let down = (0..10u8).filter(|d| key(0x30 + d) || key(0x60 + d)).fold(0, |all, d| all | 1u16 << d);
        let new = down & !std::mem::replace(&mut self.before, down);
        if !std::mem::replace(&mut self.started, true) {
            return None;
        }
        (new != 0).then(|| new.trailing_zeros() as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_accent_becomes_a_letter_names_accept() {
        for (accent, wanted) in [('´', "áéíóúçśńź"), ('~', "ãõñ"), ('^', "âêîôû"), ('`', "àèìòù"), ('¨', "äëïöü")] {
            let made: String = "aeioucsnz".chars().map(|c| with_accent(accent, c)).filter(|c| !c.is_ascii()).collect();
            assert_eq!(made, wanted, "{accent}");
            assert!(made.chars().all(vicecrew_core::gang::name_letter));
        }
        assert_eq!((with_accent('~', 'k'), with_accent('´', 'Á')), ('k', 'Á'));
        assert!(is_text(0x51, false) && is_text(0x08, false) && !is_text(0x20, false) && is_text(0x20, true));
        // The arrows, Enter, Ctrl and Esc still belong to the menu.
        assert!([0x25, 0x26, 0x27, 0x28, 0x0D, 0xA2, 0x1B, 0x02].iter().all(|t| !is_text(*t, true)));
    }
}
