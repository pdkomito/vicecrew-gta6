//! Draws the screens into preview/<language>/ to look at them without the game:
//!
//! cargo run --release -p vicecrew-core --example screens -- [width height] [language] [folder]
//!
//! The folder has the pictures of the game to show in the windows: <name>.rgba, with the width and the height in 4 bytes
//! each before the pixels. A names.txt there has the names of the game in the language, one "English = name" per line.
//! They are not in the project: each one takes them out of the own game.
//!
//! The places and the locker come out at the size of the given screen; the app comes out as on the phone glass (576 x
//! 1024 stretched). The language is "pt-BR" or, without it, English.
use vicecrew_core::lang::{lang, set, t, Lang, Locale};
use vicecrew_core::news::{Line, News};
use vicecrew_core::{data::*, figures::*, gang::*, menu::*, painting::*, places::PLACES, png::png};

struct Frame {
    w: usize,
    h: usize,
    px: Vec<f32>,
}

impl Frame {
    fn new(w: usize, h: usize, color: [f32; 3]) -> Self {
        Frame { w, h, px: (0..w * h).flat_map(|_| color).collect() }
    }

    /// Puts the image in this rectangle, blending the four neighboring pixels as the graphics card does.
    fn put(&mut self, px: &[u8], iw: usize, ih: usize, [x, y, w, h]: [f32; 4]) {
        for ty in (y.max(0.0) as usize)..((y + h).round() as usize).min(self.h) {
            for tx in (x.max(0.0) as usize)..((x + w).round() as usize).min(self.w) {
                let u = ((tx as f32 + 0.5 - x) / w * iw as f32 - 0.5).clamp(0.0, iw as f32 - 1.0);
                let v = ((ty as f32 + 0.5 - y) / h * ih as f32 - 0.5).clamp(0.0, ih as f32 - 1.0);
                let (x0, y0) = (u as usize, v as usize);
                let (fx, fy) = (u - x0 as f32, v - y0 as f32);
                let mut c = [0.0f32; 4];
                for (dx, dy, p) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                    let i = ((y0 + dy).min(ih - 1) * iw + (x0 + dx).min(iw - 1)) * 4;
                    (0..4).for_each(|k| c[k] += px[i + k] as f32 * p);
                }
                let a = c[3] / 255.0;
                let i = (ty * self.w + tx) * 3;
                (0..3).for_each(|k| self.px[i + k] = self.px[i + k] * (1.0 - a) + c[k] * a);
            }
        }
    }

    /// The piece of a picture, over everything already here.
    fn picture(&mut self, folder: &str, p: &Picture, pos: [f32; 4]) {
        let Ok(b) = std::fs::read(format!("{folder}/{}.rgba", p.name)) else { return println!("  no picture {}", p.name) };
        let size = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let (w, h, px) = (size(0), size(4), &b[8..]);
        let [u0, v0, u1, v1] = p.uv;
        let ([x, y, pw, ph], mut piece) = (pos, Vec::new());
        let (tw, th) = ((pw.round() as usize).max(1), (ph.round() as usize).max(1));
        for j in 0..th {
            for i in 0..tw {
                let u = ((u0 + (u1 - u0) * (i as f32 + 0.5) / tw as f32) * w as f32) as usize;
                let v = ((v0 + (v1 - v0) * (j as f32 + 0.5) / th as f32) * h as f32) as usize;
                piece.extend(&px[(v.min(h - 1) * w + u.min(w - 1)) * 4..][..4]);
            }
        }
        self.put(&piece, tw, th, [x, y, pw, ph]);
    }

    fn store_away(&self, name: &str) {
        let px: Vec<u8> = self.px.chunks(3).flat_map(|p| [p[0] as u8, p[1] as u8, p[2] as u8, 255]).collect();
        std::fs::write(format!("preview/{}/{name}.png", lang().code()), png(self.w, self.h, &px)).unwrap();
    }
}

struct Money;
impl Wallet for Money {
    fn balance(&mut self) -> Option<i64> { Some(1 << 30) }
    fn charge(&mut self, _: i64) -> Result<(), Refusal> { Ok(()) }
    fn receive(&mut self, _: i64) -> Result<(), Refusal> { Ok(()) }
}

fn main() {
    let n: Vec<f32> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let viewport = Viewport { w: *n.first().unwrap_or(&1920.0), h: *n.get(1).unwrap_or(&1080.0) };
    let gray = [110.0, 118.0, 124.0];
    let folder = std::env::args().skip(1).find(|a| std::path::Path::new(a).is_dir()).unwrap_or_default();
    let language = Lang::ALL.into_iter().find(|l| std::env::args().any(|a| a == l.code())).unwrap_or_default();
    let names: &str = std::fs::read_to_string(format!("{folder}/names.txt")).unwrap_or_default().leak();
    let names = names.lines().filter_map(|l| l.split_once(" = ")).filter(|_| language != Lang::English).map(|(a, b)| (a, b.into()));
    set(std::sync::Arc::new(Locale { lang: language, places: names.collect() }));
    std::fs::create_dir_all(format!("preview/{}", lang().code())).unwrap();
    let keyboard = Hints {
        accept: Hint::Key(0x20), back: Hint::Key(0xA2), tab_left: Hint::Key(0x51), tab_right: Hint::Key(0x45),
        turn_left: Hint::Key(0x52), turn_right: Hint::Key(0x59), up: Hint::Key(0x26), down: Hint::Key(0x28),
        left: Hint::Key(0x25), right: Hint::Key(0x27),
    };
    let pad = Hints { accept: Hint::Pad("A"), back: Hint::Pad("B"), tab_left: Hint::Pad("LB"), tab_right: Hint::Pad("RB"), turn_left: Hint::Pad("X"), turn_right: Hint::Pad("Y"), ..keyboard };
    let playstation = Hints { accept: Hint::Pad("cross"), back: Hint::Pad("circle"), tab_left: Hint::Pad("L1"), tab_right: Hint::Pad("R1"), turn_left: Hint::Pad("square"), turn_right: Hint::Pad("triangle"), ..keyboard };

    let mut g = Gang::new(3);
    (g.founded, g.name, g.color, g.cash) = (true, if language == Lang::English { "The Palm Saints" } else { "Os Caras do Sul" }.into(), 0, 48_250);
    g.owners[..6].fill(OURS);
    g.owners[6] = OURS;
    g.settle(Hq { place: 6, pos: PLACES[6].pos });
    g.relations = [-80, 12, -35, 55, 0, -5, 41, -100];
    g.partners[3] = true;
    for i in 0..9 {
        let m = g.candidate(&[]).member;
        g.crew.push(Member { job: Job::ALL[i % 5], weapon: (i % 3 > 0).then_some(i as u8), vest: i % 4 == 0, xp: 60 * i as u16, loyalty: 9 * i as u8 + 20, hurt: if i == 5 { 400 } else { 0 }, follows: i == 7, ..m });
    }
    g.stock = Stock { material: 87, goods: [44, 12, 9], guns: [1, 0, 2, 0, 3, 1, 0, 0, 1, 0, 0, 2], vests: 2, medkits: 1 };
    (g.shelves, g.benches, g.makes) = (2, 1, 2);
    g.rides = vec![Owned { ride: 7, spot: Some(Spot { x: -6540.0, y: 4300.0, z: 3.0, heading: 0.0 }) }, Owned { ride: 13, spot: None }];
    for t in [Thing::Keys, Thing::Safe, Thing::Shelf(0), Thing::Drums] {
        g.put(t, Some(Spot::default()));
    }
    g.attack = Some(Attack { by: 0, place: 2, left: 96, here: false });
    g.today = Report { gathered: 80, made: 40, sold: 61, income: 7_320, turf: 1_400 };
    let mut new = Gang::new(4);
    new.color = 5;

    let scene = |name: &str, screen: Screen, tab: usize, presses: &[Button], message: Option<(&'static str, bool)>, d: &Hints, g: &Gang| {
        let mut g = g.clone();
        let mut m = Menu::default();
        m.open(screen);
        m.here = Some(Here { pos: [PLACES[6].pos[0] + 40.0, PLACES[6].pos[1], PLACES[6].pos[2]], ..Default::default() });
        m.balances = Balances { wallet: Some(4_250), buckme: Some(18_730) };
        if g.founded {
            let guard = Order::All(Job::Guard);
            let day = News::Day { report: g.today, wages: g.crew.iter().map(Member::wage).sum() };
            for (who, text) in [("Rico", day.line(&g).text), ("", guard.text().into()), ("Dre", guard.answer(&g))] {
                m.hear(Line { who: who.into(), text });
            }
        }
        (0..tab).for_each(|_| { m.press(Button::TabRight, &mut g, &mut Money); });
        presses.iter().for_each(|b| { m.press(*b, &mut g, &mut Money); });
        if let Some((text, good)) = message { m.say(t(text), good); }
        let t0 = std::time::Instant::now();
        let layers = paint(&m, &g, m.balances, d, viewport);
        println!("{name}: {} layers in {:.1} ms", layers.len(), t0.elapsed().as_secs_f64() * 1000.0);
        let glass = m.screen().is_some_and(|s| s.on_phone());
        let mut q = if glass { Frame::new(864, 1536, [0.0; 3]) } else { Frame::new(viewport.w as usize, viewport.h as usize, gray) };
        for c in &layers {
            let at = |[x, y, w, h]: [f32; 4]| if glass { [x * 864.0, y * 1536.0, w * 864.0, h * 1536.0] } else { [x, y, w, h] };
            for p in c.pictures.iter().filter(|p| p.pos[2] > 0.0 && !folder.is_empty()) {
                q.picture(&folder, p, at(p.pos));
            }
            q.put(&c.canvas.px, c.canvas.w, c.canvas.h, at(c.pos));
        }
        q.store_away(name);
    };
    use Button::*;
    scene("start", Screen::Start, 0, &[Down], None, &keyboard, &new);
    scene("name", Screen::Start, 0, &[Accept, Down, Accept, Right, Accept, Right, Accept], None, &keyboard, &new);
    scene("home", Screen::Home, 0, &[Down], None, &keyboard, &g);
    scene("home-end", Screen::Home, 0, &[Up], Some(("Bought", true)), &keyboard, &g);
    scene("group", Screen::Group, 0, &[Down], None, &keyboard, &g);
    scene("crew", Screen::Crew, 0, &[Down, Down, Down, Down, Down, Down], None, &keyboard, &g);
    scene("member", Screen::Member(2), 0, &[], None, &keyboard, &g);
    scene("member-hurt", Screen::Member(5), 0, &[Down], None, &keyboard, &g);
    scene("gun", Screen::Gun(1), 0, &[Down, Down], None, &keyboard, &g);
    scene("business", Screen::Business, 0, &[], None, &keyboard, &g);
    scene("cash", Screen::Cash, 0, &[Down, Down], Some(("Not enough money", false)), &keyboard, &g);
    scene("stash", Screen::Stash, 0, &[], None, &keyboard, &g);
    scene("stash-guns", Screen::Stash, 0, &[Down, Down, Down, Down], None, &keyboard, &g);
    scene("stash-end", Screen::Stash, 0, &[Up, Up, Up], None, &keyboard, &g);
    scene("gangs", Screen::Gangs, 0, &[Down, Down], None, &keyboard, &g);
    scene("rival", Screen::Rival(3), 0, &[], None, &keyboard, &g);
    scene("rival-hostile", Screen::Rival(0), 0, &[Down], None, &keyboard, &g);
    scene("shop", Screen::Shop, 0, &[], None, &keyboard, &g);
    scene("shop-guns", Screen::ShopGuns, 0, &[Down, Down, Down, Down, Down], None, &keyboard, &g);
    scene("shop-rides", Screen::ShopRides, 0, &[], None, &keyboard, &g);
    scene("shop-base", Screen::ShopBase, 0, &[Down], None, &keyboard, &g);
    scene("shop-rides-end", Screen::ShopRides, 0, &[Up, Up], None, &keyboard, &new);
    scene("garage", Screen::Garage, 0, &[], None, &keyboard, &g);
    scene("vehicle", Screen::Vehicle(0), 0, &[], None, &keyboard, &g);
    scene("base", Screen::Base, 0, &[Down], None, &keyboard, &g);
    scene("base-end", Screen::Base, 0, &[Up], None, &keyboard, &g);
    scene("places", Screen::Places, 0, &[Down, Down, Down], None, &keyboard, &g);
    scene("places-sale", Screen::Places, 1, &[Down], None, &pad, &g);
    scene("places-empty", Screen::Places, 3, &[], None, &keyboard, &new);
    scene("place-buy", Screen::Place(30), 0, &[], Some(("Bought", true)), &keyboard, &g);
    scene("place-attack", Screen::Place(12), 0, &[Extra], None, &keyboard, &g);
    scene("place-ours", Screen::Place(1), 0, &[Extra, Extra], None, &pad, &g);
    scene("places-ps", Screen::Places, 1, &[Down], None, &playstation, &g);
    scene("place-ours-ps", Screen::Place(1), 0, &[Extra, Extra], None, &playstation, &g);
    scene("name-ps", Screen::Start, 0, &[Accept, Down, Accept, Right, Accept, Right, Accept], None, &playstation, &new);
    scene("home-ps", Screen::Home, 0, &[Down], None, &playstation, &g);
    scene("furniture", Screen::Furniture, 0, &[], None, &keyboard, &g);
    let pieces = [("keys", Thing::Keys), ("safe", Thing::Safe), ("guns", Thing::Guns), ("gear", Thing::Gear), ("shelf", Thing::Shelf(0)), ("drums", Thing::Drums), ("bench", Thing::Bench(0))];
    for (name, thing) in pieces {
        scene(&format!("piece-{name}"), Screen::Piece(thing), 0, &[], None, &keyboard, &g);
        scene(&format!("piece-{name}-new"), Screen::Piece(thing), 0, &[], None, &pad, &new);
    }
    scene("doors-empty", Screen::Doors, 0, &[], None, &keyboard, &g);
    let front = Door { id: 1, pos: PLACES[6].pos, heading: 0.0, width: 1.1, open: false, faces_out: true, was_free: false, by: 0 };
    (g.doors, g.code) = (vec![front, Door { id: 2, pos: PLACES[6].pos, open: true, width: 3.4, ..front }], Some(2468));
    scene("doors", Screen::Doors, 0, &[], None, &keyboard, &g);
    scene("door", Screen::Door(0), 0, &[], None, &keyboard, &g);
    scene("door-open", Screen::Door(1), 0, &[Down], None, &pad, &g);
    scene("keypad", Screen::Keypad(0), 0, &[], None, &keyboard, &g);
    scene("keypad-pad", Screen::Keypad(0), 0, &[Accept, Right, Accept], None, &pad, &g);
    scene("keypad-ps", Screen::Keypad(0), 0, &[], Some(("Wrong code", false)), &playstation, &g);
    scene("talk", Screen::Talk(2), 0, &[], None, &keyboard, &g);
    scene("talk_gun", Screen::TalkGun(2), 0, &[Down], None, &keyboard, &g);
    for color in [1, 2, 3, 4, 5, 6, 7] {
        g.color = color;
        scene(&format!("home-color{color}"), Screen::Home, 0, &[Down, Down], None, &keyboard, &g);
    }

    for (name, hints) in [("move", &keyboard), ("move-pad", &pad), ("move-ps", &playstation)] {
        let mut q = Frame::new(viewport.w as usize, viewport.h as usize, gray);
        for c in paint_moving(hints, viewport) {
            q.put(&c.canvas.px, c.canvas.w, c.canvas.h, c.pos);
        }
        q.store_away(name);
    }
    let mut q = Frame::new(864, 1536, [0.0; 3]);
    for c in paint_splash(&g) {
        q.put(&c.canvas.px, c.canvas.w, c.canvas.h, [0.0, c.pos[1] * 1536.0, 864.0, c.pos[3] * 1536.0]);
    }
    q.store_away("opening");
    let i = app_icon();
    let mut q = Frame::new(i.w, i.h, gray);
    q.put(&i.px, i.w, i.h, [0.0, 0.0, i.w as f32, i.h as f32]);
    q.store_away("icon-app");
    // The map icon: at the size it is delivered and at the minimap's, over dark, medium and light ground.
    let i = map_icon();
    let mut q = Frame::new(192, 128, gray);
    for (n, tone) in [30.0, 118.0, 215.0].into_iter().enumerate() {
        for y in n * 128 / 3..(n + 1) * 128 / 3 {
            q.px[y * 192 * 3..(y + 1) * 192 * 3].fill(tone);
        }
        q.put(&i.px, i.w, i.h, [148.0, n as f32 * 42.0 + 9.0, 24.0, 24.0]);
    }
    q.put(&i.px, i.w, i.h, [0.0, 0.0, 128.0, 128.0]);
    q.store_away("icon-map");
}
