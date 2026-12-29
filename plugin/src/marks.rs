//! The mod's icons on the map: the places of the gang, who would join and who is attacking.

use crate::bridge::{joaat, Bridge, Plate, V3};
use crate::official::Dress;
use std::collections::HashMap;
use vicecrew_core::figures::map_icon;
use vicecrew_core::gang::Job;

/// `BLIP_STYLE_SAFEHOUSE`: shows on the whole map, from any distance. The crown takes the place of its house, and the
/// plate stays.
const SAFEHOUSE: u32 = 0xFA79_D23F;
/// Seconds between attempts to give the figure to the map, and how many there are.
const RETRY: f64 = 5.0;
const ATTEMPTS: u32 = 24;
/// Seconds between checks that the icons are still there, and how many turns it takes to go over all of them.
const RECHECK: f64 = 0.5;
const TURNS: u32 = 4;
/// After putting back this many vanished icons, the mod stops checking: a game that does not say where they are would
/// fill the map.
const VANISHED: u32 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The crown, on the color of the gang.
    Crown,
    /// Someone friendly.
    Friend,
    /// Someone of the gang at this job.
    Work(Job),
    Enemy,
    Goal,
}

impl Look {
    fn number(self) -> u64 {
        match self {
            Look::Crown => 0,
            Look::Friend => 1,
            Look::Enemy => 2,
            Look::Goal => 3,
            Look::Work(job) => 4 + job as u64,
        }
    }
}

/// `BLIP_MODIFIER_SHORT_RANGE`: far away the icon leaves the small map, and does not stay at its edge. It is still on the
/// whole one.
const SHORT_RANGE: u32 = 0x5252_1B55;
/// The red of the ones who are after the player.
const ENEMY: u32 = 0xC8_102E;

/// The color of each job on the map.
pub fn color_of(job: Job) -> u32 {
    match job {
        Job::Gather => 0xFF_8A3D,
        Job::Make => 0xA6_72FF,
        Job::Sell => 0x4C_C97A,
        Job::Guard => 0x58_92FF,
        Job::Idle => 0xB4_B4BE,
    }
}

/// One icon that should be on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub key: u32,
    pub look: Look,
    pub pos: V3,
    /// What shows with the pointer over it.
    pub name: String,
}

struct Posted {
    mark: Mark,
    id: i32,
}

#[derive(Default)]
pub struct Marks {
    figure: Option<u32>,
    /// The style of each color the gang had since the game opened, and what the icons of the game wear with it.
    crowns: HashMap<u32, (u32, Option<Dress>)>,
    crown: Option<u32>,
    dress: Option<Dress>,
    enemy: Option<u32>,
    jobs: HashMap<u32, u32>,
    attempts: u32,
    retry_at: f64,
    posted: Vec<Posted>,
    /// The ones the game has not removed yet: only the script that made them can.
    leaving: Vec<(i32, V3)>,
    names: HashMap<String, u32>,
    /// The keys of the cards of the places.
    cards: Vec<u32>,
    verify_at: f64,
    turn: u32,
    vanished: u32,
}

/// The game gives the number of an icon that vanished to another one: only the one at the place where the mod put it
/// is the mod's.
pub fn ours(p: &Bridge, id: i32, pos: V3) -> bool {
    p.icon_where(id).is_some_and(|l| (l[0] - pos[0]).hypot(l[1] - pos[1]) < 0.5)
}

impl Marks {
    /// Gives the crown to the map, once per game session and color. `ground` is what paints the ground of a place.
    pub fn prepare(&mut self, p: &Bridge, now: f64, (r, g, b): (u8, u8, u8), ground: u32) {
        let color = u32::from_be_bytes([0, r, g, b]);
        if let Some((style, dress)) = self.crowns.get(&color).copied() {
            self.dress = dress;
            if self.crown.replace(style).is_some_and(|old| old != style) {
                // The ones on the map have the color of before.
                let (old, rest) = std::mem::take(&mut self.posted).into_iter().partition(|x| x.mark.look == Look::Crown);
                self.posted = rest;
                self.leaving.extend(Vec::<Posted>::into_iter(old).map(|x| (x.id, x.mark.pos)));
            }
            return;
        }
        if self.attempts >= ATTEMPTS || now < self.retry_at {
            return;
        }
        self.retry_at = now + RETRY;
        self.attempts += 1;
        if self.figure.is_none() {
            let image = map_icon();
            self.figure = p.map_figure("vicecrew_crown", Plate::House, image.w, &image.px);
        }
        match self.figure.and_then(|f| p.map_style(&format!("vicecrew_place_{color:06x}"), SAFEHOUSE, f, color)) {
            Some(style) => {
                let image = map_icon();
                let dress = p.map_figure("vicecrew_crown_gang", Plate::Gang, image.w, &image.px)
                    .and_then(|figure| Some(Dress { figure, style: p.map_style(&format!("vicecrew_turf_{color:06x}"), ground, figure, color)? }));
                self.crowns.insert(color, (style, dress));
                (self.attempts, self.retry_at) = (0, now);
                p.log_line(&format!("map icon ready: style {style:08X}, plate {color:06X}, on the icons of the game {:08X}", dress.map_or(0, |d| d.style)));
            }
            None if self.attempts == ATTEMPTS => p.log_line("the map did not accept the crown; the places of the gang go without an icon"),
            None => {}
        }
    }

    /// What the icons of the game wear in the color of the gang: `Err` while the map did not answer yet.
    pub fn dress(&self) -> Result<Option<Dress>, ()> {
        if self.crown.is_some() || self.attempts >= ATTEMPTS { Ok(self.dress) } else { Err(()) }
    }
    fn style(&mut self, p: &Bridge, look: Look) -> Option<u32> {
        let goal = joaat("blip_style_objective");
        Some(match look {
            Look::Crown => return self.crown,
            Look::Friend => joaat("blip_style_companion"),
            // The game's own style for enemies does not show on a point: its dot of the objective, in red.
            Look::Enemy => *self.enemy.get_or_insert_with(|| p.map_style("vicecrew_enemy", goal, 0, ENEMY).unwrap_or(goal)),
            Look::Goal => goal,
            Look::Work(job) => *self.jobs.entry(color_of(job)).or_insert_with_key(|c| p.map_style(&format!("vicecrew_job_{c:06x}"), goal, 0, *c).unwrap_or(goal)),
        })
    }
    fn name(&mut self, p: &Bridge, text: &str) -> Option<u32> {
        if let Some(k) = self.names.get(text) {
            return Some(*k);
        }
        let k = p.text_key(text)?;
        self.names.insert(text.into(), k);
        Some(k)
    }
    /// The words of a place are always under the same key, because they change all the time and a text only gets out of
    /// the game's memory with the session.
    fn card(&mut self, p: &Bridge, m: &Mark) -> Option<u32> {
        let k = joaat(&format!("vicecrew_card_{}", m.key));
        if !p.override_text(k, &m.name) {
            return self.name(p, &m.name);
        }
        if !self.cards.contains(&k) {
            self.cards.push(k);
        }
        Some(k)
    }

    /// Leaves on the map exactly these.
    pub fn sync(&mut self, p: &Bridge, now: f64, wanted: &[Mark]) {
        let checks = now >= self.verify_at && self.vanished < VANISHED;
        if checks {
            self.verify_at = now + RECHECK;
            self.turn = (self.turn + 1) % TURNS;
        }
        for mut x in std::mem::take(&mut self.posted) {
            let same = |m: &&Mark| m.key == x.mark.key && m.look == x.mark.look && (m.name == x.mark.name || m.look == Look::Crown);
            let Some(m) = wanted.iter().find(same) else {
                self.leaving.push((x.id, x.mark.pos));
                continue;
            };
            if checks && x.mark.key % TURNS == self.turn && !ours(p, x.id, x.mark.pos) {
                self.vanished += 1;
                if [1, VANISHED].contains(&self.vanished) {
                    p.log_line(&format!("the game removed the icon {:?}, and the mod puts another: {} so far", x.mark.name, self.vanished));
                }
                continue;
            }
            if m.name != x.mark.name {
                if let Some(n) = self.card(p, m) {
                    p.icon_name(x.id, n);
                }
                x.mark.name.clone_from(&m.name);
            }
            if (m.pos[0] - x.mark.pos[0]).hypot(m.pos[1] - x.mark.pos[1]) > 0.3 {
                if !ours(p, x.id, x.mark.pos) {
                    continue;
                }
                p.icon_move(x.id, m.pos);
                x.mark.pos = m.pos;
            }
            self.posted.push(x);
        }
        for m in wanted {
            if self.posted.iter().any(|x| x.mark.key == m.key && x.mark.look == m.look) {
                continue;
            }
            let Some(style) = self.style(p, m.look) else { continue };
            let Some(id) = p.icon_new(style, m.pos) else {
                p.log_once(0x800, "the game did not make an icon on the map");
                continue;
            };
            let name = if m.look == Look::Crown { self.card(p, m) } else { self.name(p, &m.name) };
            if let Some(n) = name {
                p.icon_name(id, n);
            }
            match m.look {
                Look::Crown => {}
                Look::Work(_) => {
                    let took = p.icon_with(id, SHORT_RANGE);
                    p.log_once(0x831, &format!("the icon of who works leaves the small map when it is far: {took}"));
                    p.icon_scale(id, 0.8);
                }
                _ => p.icon_scale(id, 0.8),
            }
            if p.first_time(0x810 + m.look.number()) {
                p.log_line(&format!("first icon {:?} on the map, at {:.1}, {:.1}; the game says {:?}", m.look, m.pos[0], m.pos[1], p.icon_where(id)));
            }
            // The game may give out again the number of one it removed by itself.
            self.leaving.retain(|s| s.0 != id);
            self.posted.push(Posted { mark: m.clone(), id });
        }
    }

    /// Every frame, tries to remove the ones left over.
    pub fn update(&mut self, p: &Bridge) {
        self.leaving.retain(|(id, pos)| ours(p, *id, *pos) && !p.icon_remove(*id));
    }
    pub fn remove_every(&mut self, p: &Bridge) {
        self.leaving.extend(self.posted.drain(..).map(|x| (x.id, x.mark.pos)));
        self.update(p);
        self.cards.drain(..).for_each(|k| p.restore_text(k));
    }
    /// The game loaded another save.
    pub fn forget(&mut self) {
        self.posted.clear();
        self.leaving.clear();
    }
    /// The number the game gave to this one, if it is on the map.
    pub fn id_of(&self, key: u32) -> Option<i32> {
        self.posted.iter().find(|x| x.mark.key == key).map(|x| x.id)
    }
    pub fn how_many(&self) -> usize {
        self.posted.len()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_crown_comes_from_the_safehouse() {
        assert_eq!(super::SAFEHOUSE, crate::bridge::joaat("BLIP_STYLE_SAFEHOUSE"));
        assert_eq!(super::SHORT_RANGE, crate::bridge::joaat("BLIP_MODIFIER_SHORT_RANGE"));
    }
}
