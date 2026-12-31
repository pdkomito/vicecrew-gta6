//! Orders from the test tools, for trying things with the game open. This file is not in the mod that goes out.

use crate::game::Mod;
use std::cell::Cell;
use vicecrew_core::data::OURS;
use vicecrew_core::gang::Hq;
use vicecrew_core::places::PLACES;

/// What the game itself writes on the card and at the top of the map, as it does in English.
const IN_ENGLISH: [(u32, &str); 8] = [
    (0x11FD_5156, "Security"),
    (0x548D_0BEC, "~COLOR_YELLOW~Low~s~"),
    (0x3E80_3701, "~COLOR_ORANGE~Medium~s~"),
    (0x6FA2_E52A, "~COLOR_RED~High~s~"),
    (0x717F_A2B8, "~COLOR_GREY~None~s~"),
    (0x6334_1436, "MAP"),
    (0x8860_E613, "Map"),
    (0x00CF_48B7, "Map"),
];

thread_local!(static DUE: Cell<f64> = const { Cell::new(0.0) });

impl Mod {
    /// One order per line, in a file that is taken away once read.
    pub(crate) fn rehearse(&mut self) {
        if self.now < DUE.get() {
            return;
        }
        DUE.set(self.now + 0.25);
        let path = std::env::temp_dir().join("vicecrew_orders.txt");
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        let _ = std::fs::remove_file(&path);
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            let Some(g) = &mut self.gang else { return };
            match words[..] {
                ["follow"] => (0..g.crew.len()).for_each(|i| _ = g.follow(i, true)),
                ["stay"] => (0..g.crew.len()).for_each(|i| _ = g.follow(i, false)),
                ["fit"] => {
                    if let Some((h, pos)) = self.p.player_ped().and_then(|h| Some((h, self.p.pos(h)?))) {
                        let said = self.fit_keypad(h, pos);
                        self.p.log_line(&format!("rehearsal: {said:?}"));
                    }
                }
                ["well"] => g.crew.iter_mut().for_each(|m| m.hurt = 0),
                // What the furniture shows: nothing, a little, or all it holds.
                ["stock", n] => {
                    let n = n.parse::<u32>().unwrap_or(0).min(100);
                    let room = g.room();
                    g.stock.material = room * n / 100;
                    g.stock.goods = [room / 2, room / 4, room / 4].map(|m| m * n / 100);
                    g.stock.guns = std::array::from_fn(|i| if i % 2 == 0 { (n / 40) as u8 } else { 0 });
                    (g.stock.vests, g.stock.medkits) = ((n / 20) as u8, (n / 20) as u8);
                }
                ["unfurnish"] => g.things = Default::default(),
                // A piece by its number, right where a picture needs it.
                ["put", n, x, y, z, turn] => {
                    let real = |t: &str| t.parse::<f32>().unwrap_or(0.0);
                    let thing = vicecrew_core::gang::Thing::ALL[n.parse::<usize>().unwrap_or(0) % vicecrew_core::gang::THINGS];
                    g.put(thing, Some(vicecrew_core::gang::Spot { x: real(x), y: real(y), z: real(z), heading: real(turn).to_radians() }));
                }
                ["code", c] => g.code = c.parse().ok(),
                ["own", n] | ["lose", n] | ["home", n] => {
                    let n = n.parse::<u8>().unwrap_or(0).min(39);
                    g.owners[n as usize] = if words[0] == "lose" { PLACES[n as usize].owner } else { OURS };
                    if words[0] == "home" {
                        g.settle(Hq { place: n, pos: PLACES[n as usize].pos });
                    }
                }
                ["language", code] => {
                    if let Some(l) = vicecrew_core::lang::Lang::ALL.into_iter().find(|l| l.code() == code) {
                        self.language.hold(l);
                        vicecrew_core::lang::set(self.language.locale.clone());
                        self.repaint = true;
                        for (key, text) in IN_ENGLISH {
                            if code == "en" { _ = self.p.override_text(key, text) } else { self.p.restore_text(key) }
                        }
                    }
                }
                // How the game has each of these doors now, by their numbers.
                ["doors", ..] => for w in &words[1..] {
                    let Ok(door) = u64::from_str_radix(w, 16) else { continue };
                    let p = &self.p;
                    p.log_line(&format!("rehearsal: door {w}: here {}, locked {}, closed {}, keypad {:?}", p.door_is_here(door), p.door_is_locked(door), p.door_is_closed(door),
                        g.doors.iter().find(|d| d.id == door).map(|d| (d.open, d.faces_out))));
                },
                // And the lights of a place, by its number.
                ["lamps", n] => {
                    let place = n.parse::<usize>().unwrap_or(0).min(39);
                    let now: Vec<String> = vicecrew_core::lamps::LAMPS[place].groups.iter().map(|x| format!("{:08X} is {:08X}, lit {:08X}", x.0, self.p.light_state(x.0), x.1)).collect();
                    self.p.log_line(&format!("rehearsal: lamps of {place}, the gang wants them on {}: {now:?}", g.is_lit(place as u8)));
                }
                ["words"] => crate::probe::restart(),
                ["heard"] => self.p.log_line(&format!("rehearsal: {} words", crate::probe::write())),
                ["told"] => self.p.log_line(&format!("rehearsal: fields changed and microseconds: {:?}", crate::probe::told_so_far())),
                ["bare"] => {
                    g.doors.clear();
                    g.code = None;
                }
                _ => self.p.log_line(&format!("rehearsal: {line:?} means nothing")),
            }
            self.p.log_line(&format!("rehearsal: {line}"));
        }
    }
}
