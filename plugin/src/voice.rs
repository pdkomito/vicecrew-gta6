//! What the crew says, in the voice the game gave to each one. The mod brings no sound: the game has lines for these moments,
//! and this only asks for one. A voice that does not have it answers no, and the next of the list is tried.

use crate::bridge::{Bridge, Id, V3};
use crate::prompts::distance;

/// Seconds between two lines of anyone, of the same person, and of the same moment for the same person.
const ANYONE: f64 = 2.5;
const SAME: f64 = 9.0;
const AGAIN: f64 = 25.0;
/// The same three when nothing is going on, which are the ones the game itself uses for who is on guard.
const QUIET: [f64; 3] = [20.0, 45.0, 120.0];
/// A line that did not come out in these seconds is no longer about what happened.
const LATE: f64 = 3.0;
/// Meters from the player within which someone is worth hearing.
const HEARD: f32 = 40.0;
const NEXT_TO: f32 = 9.0;
/// Seconds away after which they greet again.
const MISSED: f64 = 240.0;
/// Seconds with the player stopped before someone breaks the silence.
const STILL: f64 = 15.0;
/// Seconds without a word from anybody after which they talk even with the player on the move.
const WALKS: f64 = 45.0;
/// Two people this close to each other talk, one line each: the first of these, and the answer once the first is over.
/// The ones for the street and the ones for where the gang stays.
const TOGETHER: f32 = 5.0;
const STREET: [[u32; 2]; 4] = [[0x9DB3_171A, 0x75DC_EAE7], [0x9DB3_1B2B, 0x75DC_EEF4], [0x9DB3_1F38, 0x75DC_D205], [0x9DB3_0349, 0x75DC_D612]];
const AT_HOME: [[u32; 2]; 4] = [[0xED41_D2DB, 0x304E_B2D4], [0xED41_D6CC, 0x304E_B6CB], [0xED41_AB3D, 0x304E_BAFA], [0xED41_AF2E, 0x304E_BEE9]];
/// Seconds a line takes to begin, and the longest one waits for it to end.
const BEGINS: f64 = 0.6;
const ENDS: f64 = 12.0;
/// Two answers of no, and the voice is not asked for that line anymore.
const NO: u8 = 2;

/// From what cannot wait to what fills a silence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Moment {
    /// One of ours fell.
    Down,
    /// Told to come, to stay or to work.
    Order,
    Gift,
    Fight,
    Win,
    Loss,
    Meet,
    Taunt,
    Silence,
}
impl Moment {
    /// The names of the lines as the game wants them: joaat without its last three steps.
    fn lines(self) -> &'static [u32] {
        match self {
            Moment::Down => &[0xB44B_DB54],
            Moment::Order => &[0x0D9B_88D6, 0x8A9A_E125],
            Moment::Gift => &[0x697B_520F],
            Moment::Fight => &[0xCBC1_7D77, 0x1591_4F92],
            Moment::Win => &[0x947A_61EC, 0x3336_C14D],
            Moment::Loss => &[0x9887_FC01, 0x7AC8_B040],
            Moment::Meet => &[0x9123_729A, 0x9C02_3ECA],
            Moment::Taunt => &[0xCB5E_DD9E, 0x1591_4F92],
            Moment::Silence => &[0x5EC6_6872],
        }
    }
    fn waits(self) -> [f64; 3] {
        if self == Moment::Silence { QUIET } else { [ANYONE, SAME, AGAIN] }
    }
    /// What is said to the player comes out even if the person spoke a moment ago.
    fn answers(self) -> bool {
        matches!(self, Moment::Down | Moment::Order | Moment::Gift)
    }
}

/// Someone of the gang in the world, now.
#[derive(Clone, Copy)]
pub struct Speaker {
    pub key: u16,
    pub h: Id,
    pub pos: V3,
    pub follows: bool,
    pub fights: bool,
    pub gun: Option<u8>,
    pub voice: u32,
}

/// Someone spoke to someone else, who has the answer ready.
struct Talk {
    by: Id,
    to: u16,
    line: u32,
    since: f64,
}

struct Voice {
    key: u16,
    /// The body that already has their voice.
    h: Id,
    /// When they were last in the world, when they last spoke, and of what.
    seen: f64,
    last: f64,
    said: Vec<(Moment, f64)>,
    refused: Vec<(u32, u8)>,
    greeted: bool,
    follows: bool,
    fights: bool,
    gun: Option<u8>,
    wish: Option<(Moment, f64)>,
}

impl Voice {
    fn never_says(&self, line: u32) -> bool {
        self.refused.iter().any(|(l, n)| *l == line && *n >= NO)
    }
    fn refuse(&mut self, line: u32) {
        match self.refused.iter_mut().find(|(l, _)| *l == line) {
            Some((_, n)) => *n += 1,
            None => self.refused.push((line, 1)),
        }
    }
}

#[derive(Default)]
pub struct Voices {
    people: Vec<Voice>,
    last: f64,
    /// Something that happened to the gang: whoever is closest to the player speaks of it.
    news: Option<(Moment, f64)>,
    talk: Option<Talk>,
    turn: usize,
}

impl Voices {
    pub fn tell(&mut self, now: f64, m: Moment) {
        if self.news.is_none_or(|(of, since)| m < of || now - since > LATE) {
            self.news = Some((m, now));
        }
    }

    /// Every 0.25 s, with who is in the world. `still` is for how long the player has not moved.
    pub fn tend(&mut self, p: &Bridge, now: f64, here: &[Speaker], player: V3, still: f64) {
        for s in here {
            let near = distance(s.pos, player) < NEXT_TO;
            if self.people.iter().all(|v| v.key != s.key || v.h != s.h) {
                p.give_voice(s.h, s.voice);
                p.log_once(0x5A1E_0000 + s.key as u64, &format!("{:?} speaks with the voice {:08X}", crate::cast::Who::Member(s.key), s.voice));
            }
            let Some(v) = self.people.iter_mut().find(|v| v.key == s.key) else {
                self.people.push(Voice {
                    key: s.key, h: s.h, seen: now, last: f64::MIN, said: vec![], refused: vec![], greeted: false, follows: s.follows, fights: s.fights, gun: s.gun, wish: None,
                });
                continue;
            };
            if now - v.seen > MISSED {
                v.greeted = false;
            }
            (v.h, v.seen) = (s.h, now);
            let wish = if v.follows != s.follows {
                Some(Moment::Order)
            } else if v.gun != s.gun && s.gun.is_some() {
                Some(Moment::Gift)
            } else if s.fights {
                Some(if v.fights { Moment::Taunt } else { Moment::Fight })
            } else if !v.greeted && near {
                Some(Moment::Meet)
            } else if near && (still > STILL || now - self.last > WALKS) {
                Some(Moment::Silence)
            } else {
                None
            };
            // Said or not, in a fight or after an order nobody says hello.
            v.greeted |= wish.is_some();
            (v.follows, v.fights, v.gun) = (s.follows, s.fights, s.gun);
            if let Some(m) = wish {
                if v.wish.is_none_or(|(of, since)| m <= of || now - since > LATE) {
                    v.wish = Some((m, now));
                }
            }
        }
        if let Some((m, since)) = self.news {
            let close = here.iter().min_by(|a, b| distance(a.pos, player).total_cmp(&distance(b.pos, player)));
            if let Some(v) = close.and_then(|s| self.people.iter_mut().find(|v| v.key == s.key)) {
                v.wish = Some((m, since));
            }
            self.news = None;
        }
        if self.talk.is_some() {
            // What just happened cuts the conversation.
            let cuts = here.iter().any(|s| s.fights) || self.people.iter().any(|v| v.wish.is_some_and(|(m, since)| m < Moment::Meet && now - since <= LATE));
            if !cuts && !self.answer(p, now, here) {
                return;
            }
            self.talk = None;
        }
        self.speak(p, now, here, player);
    }

    /// The other one answers when the first is done. False while there is still something to wait for.
    fn answer(&mut self, p: &Bridge, now: f64, here: &[Speaker]) -> bool {
        let Some(t) = &self.talk else { return true };
        // Whoever asked may have left meanwhile.
        if here.iter().all(|s| s.h != t.by) {
            return true;
        }
        let lasts = now - t.since;
        if lasts < BEGINS || lasts < ENDS && p.is_talking(t.by) {
            return false;
        }
        let Some((s, v)) = here.iter().find(|s| s.key == t.to).zip(self.people.iter_mut().find(|v| v.key == t.to)) else { return true };
        let took = p.say(s.h, t.line);
        p.log_once(0x5A1F_0000, &format!("two of the crew talk: answered {:08X} after {lasts:.1} s: {took}", t.line));
        if took {
            (v.last, self.last) = (now, now);
        } else {
            v.refuse(t.line);
        }
        true
    }

    /// Someone says something to who is next to them.
    fn talk(&mut self, p: &Bridge, now: f64, here: &[Speaker], i: usize) -> bool {
        let Some(s) = here.iter().find(|s| s.key == self.people[i].key) else { return false };
        let [line, back] = (if s.follows { STREET } else { AT_HOME })[self.turn % 4];
        let other = here.iter().find(|o| {
            o.key != s.key && !o.fights && distance(o.pos, s.pos) < TOGETHER && self.people.iter().any(|v| v.key == o.key && !v.never_says(back))
        });
        let Some(other) = other.filter(|_| !self.people[i].never_says(line)) else { return false };
        if !p.say(s.h, line) {
            self.people[i].refuse(line);
            return false;
        }
        self.talk = Some(Talk { by: s.h, to: other.key, line: back, since: now });
        for v in self.people.iter_mut().filter(|v| v.key == s.key || v.key == other.key) {
            v.last = now;
            v.wish = None;
            v.said.retain(|(of, _)| *of != Moment::Silence);
            v.said.push((Moment::Silence, now));
        }
        self.last = now;
        true
    }

    /// One person at a time, and the ones who want to say the same take turns.
    fn speak(&mut self, p: &Bridge, now: f64, here: &[Speaker], player: V3) {
        self.turn = self.turn.wrapping_add(1);
        let (turn, n, last) = (self.turn, self.people.len().max(1), self.last);
        let ready = |v: &Voice| {
            let (m, since) = v.wish?;
            let [anyone, same, again] = m.waits();
            let s = here.iter().find(|s| s.key == v.key && distance(s.pos, player) < HEARD)?;
            let fresh = v.said.iter().all(|(of, at)| *of != m || now - at > if m == Moment::Order { SAME } else { again });
            (now - since <= LATE && now - last > anyone && (m.answers() || now - v.last > same) && fresh).then_some((m, s.h))
        };
        let next = self.people.iter().enumerate().filter_map(|(i, v)| ready(v).map(|(m, h)| (m, (i + turn) % n, i, h))).min_by_key(|x| (x.0, x.1));
        let Some((m, _, i, h)) = next else { return };
        self.people[i].wish = None;
        if p.is_talking(h) || m == Moment::Silence && self.talk(p, now, here, i) {
            return;
        }
        let v = &mut self.people[i];
        for line in m.lines() {
            if v.never_says(*line) {
                continue;
            }
            if p.say(h, *line) {
                p.log_once(0x5A1D_0000 + m as u64, &format!("someone of the crew speaks for the first time of {m:?}: {line:08X}"));
                (v.last, self.last) = (now, now);
                v.said.retain(|(of, _)| *of != m);
                v.said.push((m, now));
                return;
            }
            v.refuse(*line);
        }
        // None of them: not to ask again on every look.
        v.said.retain(|(of, _)| *of != m);
        v.said.push((m, now));
    }
}
