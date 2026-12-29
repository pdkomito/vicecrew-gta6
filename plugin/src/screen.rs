//! Paints the screens on a separate thread, so as not to hold the game, and puts the finished layers on the screen.
//!
//! Delivering an image to the game costs 2 to 3 ms near 1 MB: at most one goes per frame, and only the one that
//! changed.

use crate::bridge::{mm3_64, Bridge, Image, NO_ROOM};
use vicecrew_core::gang::Gang;
use vicecrew_core::lang::{self, Locale};
use vicecrew_core::menu::{Menu, Balances};
use vicecrew_core::painting::{paint, paint_splash, paint_moving, Layer, Hints, Part, Picture, Viewport};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

/// What to paint. The turn separates what still matters from what arrived after the screen closed.
pub enum Scene {
    Menu { menu: Menu, gang: Box<Gang>, balances: Balances },
    /// The symbol on the glass, while the app opens.
    Splash(Box<Gang>),
    Move,
}

struct Job {
    turn: u32,
    scene: Scene,
    hints: Hints,
    viewport: Viewport,
    locale: Arc<Locale>,
}

struct Ready {
    turn: u32,
    layers: Vec<Layer>,
    ms: f64,
}

/// VISE accepts 64 images in the whole game, for all mods: these are the mod's, used in rotation.
const SLOTS: usize = 16;
/// Frames without use until a place gets another image: before that the game may still be drawing the old one.
const REST: u64 = 2;
/// Seconds until a screen that should appear whole appears as it is.
const PATIENCE: f64 = 1.0;
/// Seconds until asking again for a place VISE refused.
const REFUSAL: f64 = 5.0;
/// The game's own pictures. Seconds between two questions about the same one: even a loaded one, which the game may
/// throw away if it was the game that loaded it. And seconds until giving back the ones no screen uses.
const PICTURE_ASKS: f64 = 0.25;
const PICTURE_RESTS: f64 = 2.0;
/// How many can be asked for in one frame, and held at once: VISE holds 32 for all the mods.
const PICTURES_A_FRAME: usize = 2;
const PICTURES: usize = 16;

#[derive(Default)]
struct Slot {
    image: Option<Image>,
    checksum: u64,
    size: (usize, usize),
    /// The last frame in which it appeared.
    used_at: u64,
}

struct Placed {
    part: Part,
    pos: [f32; 4],
    slot: usize,
    group: usize,
    pictures: Vec<Picture>,
}

/// One of the game's pictures some screen uses.
struct Held {
    key: u64,
    loaded: bool,
    since: f64,
    ask_at: f64,
    used_at: f64,
}

struct Missing {
    layer: Layer,
    group: usize,
}

pub struct Display {
    outbox: Option<Sender<Job>>,
    inbox: Receiver<Ready>,
    worker: Option<JoinHandle<()>>,
    busy: bool,
    turn: u32,
    slots: [Slot; SLOTS],
    on_screen: Vec<Placed>,
    /// From the newest painting: the order of drawing, and the layers the game does not have yet.
    order: Vec<Part>,
    missing: Vec<Missing>,
    /// Already in the game, waiting for the rest of the group: the opening screen and the halves of a figure only
    /// appear whole.
    is_waiting: Vec<Placed>,
    pictures: HashMap<&'static str, Held>,
    since: f64,
    /// How many paintings in a row arrived before this part went: while holding an arrow, none is left behind.
    lags: HashMap<Part, u32>,
    frame: u64,
    refused_until: f64,
    pub paintings: u32,
    pub deliveries: u32,
    /// The worst times, for the log: painting and delivering to the game.
    pub worst_painting: f64,
    pub worst_delivery: f64,
}

/// The two halves of a large figure: the second right below the first, with the same width. The top one may go up to 4
/// rows under the other, so that the game does not show the seam.
fn halves(up: &Layer, down: &Layer) -> bool {
    let (a, b) = (up.pos, down.pos);
    let near = |x: f32, y: f32| (x - y).abs() <= a[2] * 0.004;
    let strips = (a[1] + a[3] - b[1]) / (a[3] / up.canvas.h.max(1) as f32);
    near(a[0], b[0]) && near(a[2], b[2]) && (-0.6..=4.4).contains(&strips)
}

impl Display {
    pub fn new() -> Self {
        let (outbox, jobs) = channel::<Job>();
        let (delivery, inbox) = channel();
        let worker = std::thread::Builder::new().name("vicecrew-paint".into()).spawn(move || {
            for t in jobs {
                let now = Instant::now();
                lang::set(t.locale.clone());
                let layers = match &t.scene {
                    Scene::Menu { menu, gang, balances } => paint(menu, gang, *balances, &t.hints, t.viewport),
                    Scene::Splash(gang) => paint_splash(gang),
                    Scene::Move => paint_moving(&t.hints, t.viewport),
                };
                if delivery.send(Ready { turn: t.turn, layers, ms: now.elapsed().as_secs_f64() * 1000.0 }).is_err() {
                    return;
                }
            }
        }).ok();
        Display {
            outbox: Some(outbox),
            inbox,
            worker,
            busy: false,
            turn: 0,
            slots: Default::default(),
            on_screen: Vec::new(),
            order: Vec::new(),
            missing: Vec::new(),
            is_waiting: Vec::new(),
            pictures: HashMap::new(),
            since: 0.0,
            lags: HashMap::new(),
            frame: 0,
            refused_until: 0.0,
            paintings: 0,
            deliveries: 0,
            worst_painting: 0.0,
            worst_delivery: 0.0,
        }
    }

    /// A new screen starts, or the open one closed: what was there leaves at once.
    pub fn clear_all(&mut self) {
        self.turn += 1;
        self.on_screen.clear();
        self.is_waiting.clear();
        self.missing.clear();
    }

    /// Can another painting be requested? A group that already started to go finishes first.
    pub fn is_free(&self) -> bool {
        !self.busy && self.is_waiting.is_empty()
    }
    pub fn is_showing(&self) -> bool {
        !self.on_screen.is_empty()
    }
    pub fn is_painting(&self) -> bool {
        self.busy || !self.missing.is_empty()
    }

    pub fn ask(&mut self, scene: Scene, hints: Hints, viewport: Viewport) {
        let t = Job { turn: self.turn, scene, hints, viewport, locale: lang::current() };
        self.busy = self.outbox.as_ref().is_some_and(|m| m.send(t).is_ok());
    }

    /// Once per frame: switches to the painting that got ready and delivers one layer to the game, at most.
    pub fn update(&mut self, p: &Bridge, now: f64) {
        self.frame += 1;
        if let Ok(r) = self.inbox.try_recv() {
            self.busy = false;
            self.worst_painting = self.worst_painting.max(r.ms);
            if r.turn == self.turn {
                self.switch_to(r.layers, now);
            }
        }
        self.deliver(p, now);
        self.show_complete_groups(now);
        self.tend_pictures(p, now);
    }

    /// Asks the game for the pictures of the screens and gives back the ones nobody uses anymore.
    fn tend_pictures(&mut self, p: &Bridge, now: f64) {
        let Display { on_screen, is_waiting, missing, pictures, .. } = self;
        let used = on_screen.iter().chain(is_waiting.iter()).flat_map(|x| &x.pictures).chain(missing.iter().flat_map(|f| &f.layer.pictures));
        for x in used {
            if let Some(h) = pictures.get_mut(x.name) {
                h.used_at = now;
            } else if pictures.len() < PICTURES {
                pictures.insert(x.name, Held { key: mm3_64(x.name), loaded: false, since: now, ask_at: now, used_at: now });
            }
        }
        pictures.retain(|_, h| {
            let stays = now - h.used_at < PICTURE_RESTS;
            if !stays {
                p.picture_free(h.key);
            }
            stays
        });
        let mut due: Vec<_> = pictures.iter_mut().filter(|(_, h)| now >= h.ask_at).collect();
        due.sort_by(|a, b| a.1.ask_at.total_cmp(&b.1.ask_at).then(a.0.cmp(b.0)));
        for (name, h) in due.into_iter().take(PICTURES_A_FRAME) {
            h.ask_at = now + PICTURE_ASKS;
            let was = h.loaded;
            h.loaded = match p.picture_load(h.key) {
                Ok(loaded) => loaded,
                Err(r) => {
                    // Without room it may come later; the rest of the answers do not change.
                    h.ask_at = if r == NO_ROOM { now + 1.0 } else { f64::MAX };
                    p.log_once(h.key ^ r as u64, &format!("the game did not give the picture {name}: VISE answered {r}"));
                    false
                }
            };
            if h.loaded && !was {
                p.log_once(h.key, &format!("picture {name} loaded in {:.2} s", now - h.since));
            }
            // Until it arrives, a question per frame: they take 0.02 to 0.03 s.
            if !h.loaded && h.ask_at < f64::MAX && now - h.since < 1.0 {
                h.ask_at = h.ask_at.min(now + 0.02);
            }
        }
    }
    /// Gives every picture back to the game.
    pub fn free_pictures(&mut self, p: &Bridge) {
        self.pictures.drain().for_each(|(_, h)| p.picture_free(h.key));
    }

    fn switch_to(&mut self, layers: Vec<Layer>, now: f64) {
        self.paintings += 1;
        // A part that no longer exists leaves at once.
        self.on_screen.retain(|x| layers.iter().any(|c| c.part == x.part));
        self.order = layers.iter().map(|c| c.part).collect();
        self.since = now;
        self.is_waiting.clear();
        for f in self.missing.drain(..) {
            *self.lags.entry(f.layer.part).or_default() += 1;
        }
        // The opening screen is a single group; after that, each layer is its own, and the halves of a figure stay in
        // the same one.
        let opens = self.on_screen.is_empty();
        let mut groups: Vec<usize> = (0..layers.len()).map(|i| if opens { 0 } else { i }).collect();
        for i in 0..layers.len() {
            if let Some(j) = (0..i).find(|j| halves(&layers[*j], &layers[i])) {
                groups[i] = groups[j];
            }
        }
        for (layer, group) in layers.into_iter().zip(groups) {
            // The image is already in the game: at most it changes place.
            match self.slots.iter().position(|v| v.image.is_some() && v.checksum == layer.checksum && v.size == (layer.canvas.w, layer.canvas.h)) {
                Some(slot) => self.is_waiting.push(Placed { part: layer.part, pos: layer.pos, slot, group, pictures: layer.pictures }),
                None => self.missing.push(Missing { layer, group }),
            }
        }
        // What was left behind goes first; after it, the smallest: the answer to a button press shows soon.
        let weight = |g: usize| {
            let of_group = || self.missing.iter().filter(|f| f.group == g);
            let late = of_group().any(|f| self.lags.get(&f.layer.part).is_some_and(|n| *n >= 3));
            (!late, of_group().map(|f| f.layer.canvas.px.len()).sum::<usize>(), g)
        };
        let weights: HashMap<usize, _> = self.missing.iter().map(|f| (f.group, weight(f.group))).collect();
        self.missing.sort_by_key(|f| weights[&f.group]);
        self.show_complete_groups(now);
    }

    /// Puts on the screen the groups that are already complete in the game, in the order the painting gave them.
    fn show_complete_groups(&mut self, now: f64) {
        let tired = now - self.since > PATIENCE;
        let (ready, are_waiting) = std::mem::take(&mut self.is_waiting).into_iter().partition(|x: &Placed| tired || self.missing.iter().all(|f| f.group != x.group));
        self.is_waiting = are_waiting;
        for x in ready {
            self.on_screen.retain(|t| t.part != x.part);
            self.on_screen.push(x);
        }
        self.on_screen.sort_by_key(|t| self.order.iter().position(|p| *p == t.part));
    }

    fn deliver(&mut self, p: &Bridge, now: f64) {
        if self.missing.is_empty() {
            return;
        }
        let taken = |i: usize| self.on_screen.iter().chain(&self.is_waiting).any(|x| x.slot == i);
        let is_free = |i: usize, v: &Slot| match v.image {
            Some(_) => !taken(i) && self.frame > v.used_at + REST,
            None => now >= self.refused_until,
        };
        let Some((slot, _)) = self.slots.iter().enumerate().filter(|(i, v)| is_free(*i, v)).min_by_key(|(_, v)| v.used_at) else {
            // VISE gives no more images and all of the mod's are in sight: a part that changed gives up its own.
            if now < self.refused_until && self.slots.iter().enumerate().all(|(i, v)| v.image.is_none() || taken(i)) {
                if let Some(i) = self.missing.iter().position(|f| self.on_screen.iter().any(|x| x.part == f.layer.part)) {
                    self.missing[..=i].rotate_right(1);
                    let part = self.missing[0].layer.part;
                    self.on_screen.retain(|x| x.part != part);
                }
            }
            return;
        };
        let c = &self.missing[0].layer;
        let start = Instant::now();
        let image = p.image(&format!("vicecrew_{slot}"), c.canvas.w, c.canvas.h, &c.canvas.px);
        self.worst_delivery = self.worst_delivery.max(start.elapsed().as_secs_f64() * 1000.0);
        if image.is_none() {
            // The other mods may have used up the 64: go on with the ones already here.
            if self.slots[slot].image.is_none() {
                self.refused_until = now + REFUSAL;
                p.log_once(0x700 + slot as u64, &format!("VISE did not accept image {} of the mod", slot + 1));
            }
            return;
        }
        let Missing { layer: c, group } = self.missing.remove(0);
        self.deliveries += 1;
        self.lags.remove(&c.part);
        self.slots[slot] = Slot { image, checksum: c.checksum, size: (c.canvas.w, c.canvas.h), used_at: self.frame };
        self.is_waiting.push(Placed { part: c.part, pos: c.pos, slot, group, pictures: c.pictures });
    }

    /// The two halves of the phone's glass are ready, and the color under their windows: with one missing, the rest would
    /// show what was in memory.
    pub fn covers_the_glass(&self) -> bool {
        [Part::Under, Part::GlassTop, Part::GlassBottom].iter().all(|q| self.on_screen.iter().any(|t| t.part == *q && self.slots[t.slot].image.is_some()))
    }

    /// Draws the layers in the order the painting gave them, each one over its pictures. The base is the corner and how
    /// much one unit of `pos` is worth, in fractions of the target.
    pub fn show(&mut self, p: &Bridge, [bx, by, sx, sy]: [f32; 4]) {
        let at = |q: [f32; 4]| [bx + q[0] * sx, by + q[1] * sy, q[2] * sx, q[3] * sy];
        for t in &self.on_screen {
            for x in t.pictures.iter().filter(|x| x.pos[2] > 0.0) {
                if let Some(h) = self.pictures.get(x.name).filter(|h| h.loaded) {
                    p.draw_picture(h.key, at(x.pos), x.uv);
                }
            }
            let v = &mut self.slots[t.slot];
            v.used_at = self.frame;
            if let Some(i) = v.image {
                // The game blends the edge of every image with what is around it: of a plain color only the middle goes.
                let uv = if t.part == Part::Under { [0.25, 0.25, 0.75, 0.75] } else { [0.0, 0.0, 1.0, 1.0] };
                p.draw(i, at(t.pos), uv);
            }
        }
    }

    pub fn close(&mut self) {
        self.outbox = None;
        if let Some(f) = self.worker.take() {
            let _ = f.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vicecrew_core::canvas::Canvas;

    fn layer(part: Part, pos: [f32; 4], side: f32, checksum: u64) -> Layer {
        Layer { part, pos, canvas: Canvas::new(side, side, 1.0), checksum, pictures: Vec::new() }
    }
    /// The game gets the first in the queue, as in `deliver`.
    fn goes(v: &mut Display) -> Part {
        let Missing { layer: c, group } = v.missing.remove(0);
        v.frame += 1;
        v.lags.remove(&c.part);
        let slot = v.slots.iter().position(|x| x.image.is_none() && x.checksum == 0).unwrap_or(0);
        v.slots[slot].checksum = c.checksum;
        v.is_waiting.push(Placed { part: c.part, pos: c.pos, slot, group, pictures: c.pictures });
        v.show_complete_groups(0.0);
        c.part
    }
    fn screen(v: &Display) -> Vec<Part> {
        v.on_screen.iter().map(|t| t.part).collect()
    }

    #[test]
    fn opens_whole_in_paint_order_and_halves_enter_together() {
        let mut v = Display::new();
        // An order that is not the enum's: the photo stays above the top.
        let order = [Part::Move, Part::Header, Part::Buttons, Part::GlassTop, Part::GlassBottom];
        let painting = |n: u64| {
            let pos = [[0.0, 0.0, 9.0, 9.0], [1.0, 1.0, 5.0, 1.0], [7.0, 1.0, 2.0, 1.0], [2.0, 3.0, 4.0, 2.0], [2.0, 5.0, 4.0, 2.0]];
            let side = [8.0, 6.0, 2.0, 4.0, 4.0];
            (0..5).map(|i| layer(order[i], pos[i], side[i], n * 10 + i as u64 + 1)).collect::<Vec<_>>()
        };
        v.switch_to(painting(1), 0.0);
        for missing in (0..5).rev() {
            assert!(v.on_screen.is_empty(), "nothing by halves");
            goes(&mut v);
            assert_eq!(v.missing.len(), missing);
        }
        assert_eq!(screen(&v), order);
        // Everything changes: the smallest goes first, and the halves appear in the same frame.
        v.switch_to(painting(2), 0.0);
        let fresh = |v: &Display| v.on_screen.iter().filter(|t| v.slots[t.slot].checksum >= 20).map(|t| t.part).collect::<Vec<_>>();
        assert_eq!((goes(&mut v), fresh(&v)), (Part::Buttons, vec![Part::Buttons]));
        assert!(v.is_free());
        goes(&mut v);
        if v.missing.iter().any(|f| f.layer.part == Part::GlassBottom) != v.missing.iter().any(|f| f.layer.part == Part::GlassTop) {
            assert_eq!(fresh(&v), [Part::Buttons], "a new half figure with an old half");
            assert!(!v.is_free(), "the group that started finishes");
        }
        while !v.missing.is_empty() {
            goes(&mut v);
            let n = fresh(&v);
            assert_eq!(n.contains(&Part::GlassTop), n.contains(&Part::GlassBottom));
        }
        assert_eq!((screen(&v), fresh(&v)), (order.to_vec(), order.to_vec()));
        // A part that no longer exists leaves at once.
        v.switch_to(painting(3).into_iter().take(2).collect(), 0.0);
        assert_eq!(screen(&v), order[..2]);
        v.close();
    }

    #[test]
    fn holding_the_arrow_leaves_no_layer_behind() {
        let mut v = Display::new();
        let parts = [Part::Background, Part::Header, Part::Message, Part::Move, Part::Buttons];
        let mut went = HashMap::new();
        v.switch_to(parts.iter().map(|p| layer(*p, [*p as u8 as f32 * 9.0, 0.0, 1.0, 1.0], 1.0, 1000 + *p as u64)).collect(), 0.0);
        parts.iter().for_each(|_| { goes(&mut v); });
        // A new painting arrives, with everything changed, every two deliveries.
        for n in 1..=30u64 {
            v.switch_to(parts.iter().enumerate().map(|(i, p)| layer(*p, [i as f32 * 9.0, 0.0, 1.0, 1.0], 1.0 + i as f32, n * 10 + i as u64)).collect(), 0.0);
            for _ in 0..2 {
                *went.entry(goes(&mut v)).or_insert(0) += 1;
            }
        }
        for p in parts {
            assert!(went[&p] >= 5, "{p:?} went {} times in 30 paintings: {went:?}", went[&p]);
        }
        v.close();
    }
}
