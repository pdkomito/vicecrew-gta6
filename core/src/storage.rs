//! What goes into the game's save: a short text, one subject per line. What does not read whole is refused, and the
//! mod does not write over it. The last line, of the doors and the lights, is only there for who has any of it to tell: the
//! saves from before do not have it. The headquarters could once be in a home of the player: such a save reads without one. And all the gang
//! kept was once in one stash, with one workbench: they become the first shelf, with the drums next to it, and the bench.

use crate::data::*;
use crate::gang::*;
use crate::places::PLACES;
use crate::turf;

const HEADER: &str = "vicecrew 1";
/// What VISE keeps for each name.
pub const LIMIT: usize = 4096;

fn joined<T: ToString>(list: impl IntoIterator<Item = T>, with: &str) -> String {
    list.into_iter().map(|v| v.to_string()).collect::<Vec<_>>().join(with)
}
fn spot_text(s: Option<Spot>) -> String {
    s.map_or("-".into(), |s| format!("{:.2},{:.2},{:.2},{:.3}", s.x, s.y, s.z, s.heading))
}
fn bits(list: &[bool; 8]) -> u32 {
    list.iter().enumerate().map(|(i, b)| (*b as u32) << i).sum()
}

pub fn write_text(g: &Gang) -> String {
    let report = |r: &Report| format!("{} {} {} {} {}", r.gathered, r.made, r.sold, r.income, r.turf);
    let s = &g.stock;
    let crew = g.crew.iter().map(|m| {
        let job = Job::ALL.iter().position(|j| *j == m.job).unwrap_or(4);
        let outfit = if m.outfit == 0 { String::new() } else { format!(",{}", m.outfit) };
        format!("{},{},{job},{},{},{},{},{},{}{outfit}", m.name, m.look, m.weapon.map_or(-1, i32::from), m.vest as u8, m.xp, m.loyalty, m.hurt, m.follows as u8)
    });
    let mut lines = vec![
        HEADER.into(),
        g.name.clone(),
        format!("{} {} {} {} {} {} {} {} {} {}", g.founded as u8, g.color, g.cash, g.makes, g.shelves, g.benches, g.calm, g.minute, g.told, g.seed),
        g.hq.map_or("-".into(), |h| format!("{} {:.2} {:.2} {:.2}", h.place, h.pos[0], h.pos[1], h.pos[2])),
        joined(g.owners, ""),
        format!("{} {} {}", joined(g.relations, " "), bits(&g.partners), bits(&g.gifted)),
        g.things.iter().chain([&g.gate]).map(|s| spot_text(*s)).collect::<Vec<_>>().join(" "),
        g.attack.map_or("-".into(), |a| format!("{} {} {} {}", a.by, a.place, a.left, a.here as u8)),
        format!("{} {} {}", report(&g.today), report(&g.yesterday), g.carry.map(|c| format!("{c:.2}")).join(" ")),
        format!("{} {} {} {} {}", s.material, joined(s.goods, " "), joined(s.guns, " "), s.vests, s.medkits),
        joined(crew, " "),
        joined(g.rides.iter().map(|r| format!("{}:{}", r.ride, spot_text(r.spot))), " "),
    ];
    // Away from the headquarters, a door as it came is found again when the player gets there.
    let home = turf::of_hq(g);
    let kept: Vec<&Door> = g.doors.iter().filter(|d| !d.is_as_given() || home.is_some_and(|h| h.holds(d.pos))).collect();
    if g.code.is_some() || !kept.is_empty() || !g.plain.is_empty() || g.dark != 0 || g.knows_page {
        let code = g.code.map_or("-".into(), |c| c.to_string());
        let marks = g.plain.iter().map(|m| format!("!{m:X}")).chain((g.dark != 0).then(|| format!("~{:X}", g.dark))).chain(g.knows_page.then(|| "+".into()));
        let doors = kept.into_iter().map(|d| {
            let by = if d.by == 0 { String::new() } else { format!(",{:X}", d.by) };
            format!("{:X},{:.2},{:.2},{:.2},{:.3},{:.2},{}{}{}{by}", d.id, d.pos[0], d.pos[1], d.pos[2], d.heading, d.width, d.open as u8, d.faces_out as u8, d.was_free as u8)
        });
        lines.push(joined(std::iter::once(code).chain(doors).chain(marks), " "));
    }
    lines.join("\n")
}

/// The numbers of a line, in order.
struct Numbers<'a>(std::str::Split<'a, char>);

impl<'a> Numbers<'a> {
    fn of(line: &'a str, by: char) -> Self {
        Numbers(line.split(by))
    }
    fn next<T: std::str::FromStr>(&mut self) -> Option<T> {
        self.0.next()?.parse().ok()
    }
    /// A number up to this one.
    fn below<T: std::str::FromStr + PartialOrd>(&mut self, limit: T) -> Option<T> {
        self.next().filter(|v| *v < limit)
    }
    fn yes(&mut self) -> Option<bool> {
        self.below(2u8).map(|v| v == 1)
    }
    fn real(&mut self) -> Option<f32> {
        self.next().filter(|v: &f32| v.is_finite() && v.abs() < 1e5)
    }
    fn end(mut self) -> Option<()> {
        self.0.next().is_none().then_some(())
    }
}

/// `Some(None)` is an empty place; `None`, a damaged one.
fn read_spot(text: &str) -> Option<Option<Spot>> {
    if text == "-" {
        return Some(None);
    }
    let mut n = Numbers::of(text, ',');
    let s = Spot { x: n.real()?, y: n.real()?, z: n.real()?, heading: n.real()? };
    n.end()?;
    Some(Some(s))
}

fn read_member(text: &str) -> Option<Member> {
    let mut n = Numbers::of(text, ',');
    let m = Member {
        name: n.next()?,
        look: n.below(LOOKS.len() as u8)?,
        job: Job::ALL[n.below(5usize)?],
        weapon: match n.below(WEAPONS.len() as i32)? {
            v if v < 0 => None,
            v => Some(v as u8),
        },
        vest: n.yes()?,
        xp: n.next()?,
        loyalty: n.below(101)?,
        hurt: n.next()?,
        follows: n.yes()?,
        // The saves of before do not have it.
        outfit: n.0.next().map_or(Some(0), |v| v.parse().ok())?,
    };
    n.end()?;
    let names = if m.is_woman() { WOMEN.len() } else { MEN.len() };
    ((m.name as usize) < names && m.loyalty > 0).then_some(m)
}

fn read_door(text: &str) -> Option<Door> {
    let mut n = Numbers::of(text, ',');
    let id = u64::from_str_radix(n.0.next()?, 16).ok()?;
    let pos = [n.real()?, n.real()?, n.real()?];
    let (heading, width) = (n.real()?, n.real()?);
    let signs = n.0.next()?.bytes().map(|b| match b { b'0' => Some(false), b'1' => Some(true), _ => None }).collect::<Option<Vec<bool>>>()?;
    let [open, faces_out, was_free] = signs.try_into().ok()?;
    // The saves of before do not say whose it is.
    let by = n.0.next().map_or(Some(0), |v| u32::from_str_radix(v, 16).ok().filter(|v| *v != 0))?;
    n.end()?;
    Some(Door { id, pos, heading, width, open, faces_out, was_free, by })
}

pub fn read_from(data: &[u8]) -> Option<Gang> {
    let text = std::str::from_utf8(data).ok()?;
    let mut lines = text.split('\n');
    if lines.next()? != HEADER {
        return None;
    }
    let mut g = Gang::new(1);
    let name = lines.next()?;
    g.name = clean_name(name);
    if g.name != name {
        return None;
    }

    let mut n = Numbers::of(lines.next()?, ' ');
    g.founded = n.yes()?;
    g.color = n.below(COLORS.len() as u8)?;
    g.cash = n.next().filter(|v| *v >= 0)?;
    g.makes = n.below(3)?;
    g.shelves = n.next().filter(|v| (1..=4).contains(v))?;
    g.benches = n.next().filter(|v| (1..=2).contains(v))?;
    g.calm = n.next()?;
    g.minute = n.next().filter(|v| (0..DAY).contains(v))?;
    g.told = n.next()?;
    g.seed = n.next()?;
    n.end()?;

    let line = lines.next()?;
    g.hq = None;
    let mut in_a_home = false;
    if line != "-" {
        let mut n = Numbers::of(line, ' ');
        let place = n.below(PLACES.len() as i32)?;
        let pos = [n.real()?, n.real()?, n.real()?];
        n.end()?;
        in_a_home = place < 0;
        g.hq = (!in_a_home).then_some(Hq { place: place as u8, pos });
    }

    let owners = lines.next()?.bytes().map(|b| Some(b.wrapping_sub(b'0')).filter(|b| *b <= OURS)).collect::<Option<Vec<u8>>>()?;
    g.owners = owners.try_into().ok()?;
    // The headquarters is always of the gang: with the old owners in it, their people would come back and fight there.
    if let Some(h) = g.hq {
        g.owners[h.place as usize] = OURS;
    }

    let mut n = Numbers::of(lines.next()?, ' ');
    for r in &mut g.relations {
        *r = n.next().filter(|v| (-100..=100).contains(v))?;
    }
    for list in [&mut g.partners, &mut g.gifted] {
        let v: u32 = n.below(256)?;
        *list = std::array::from_fn(|i| v >> i & 1 == 1);
    }
    n.end()?;

    let spots = lines.next()?.split(' ').map(read_spot).collect::<Option<Vec<_>>>()?;
    match spots[..] {
        // The pallets and the old bench had the middle on their spot, and what came after them has the back.
        [stash, bench, gate] => {
            let shelf = stash.map(|s| s.moved(0.0, 0.67));
            g.put(Thing::Shelf(0), shelf);
            g.put(Thing::Drums, shelf.map(|s| Thing::Shelf(0).beside(s, Thing::Drums)));
            g.put(Thing::Bench(0), bench.map(|s| s.moved(0.0, 0.34)));
            g.gate = gate;
        }
        _ => {
            let (gate, things) = spots.split_last()?;
            (g.things, g.gate) = (things.try_into().ok()?, *gate);
        }
    }

    let line = lines.next()?;
    g.attack = None;
    if line != "-" {
        let mut n = Numbers::of(line, ' ');
        g.attack = Some(Attack { by: n.below(8)?, place: n.below(40)?, left: n.next()?, here: n.yes()? });
        n.end()?;
    }

    let mut n = Numbers::of(lines.next()?, ' ');
    for r in [&mut g.today, &mut g.yesterday] {
        *r = Report { gathered: n.next()?, made: n.next()?, sold: n.next()?, income: n.next()?, turf: n.next()? };
    }
    for c in &mut g.carry {
        *c = n.real().filter(|v| (0.0..=1.0).contains(v))?;
    }
    n.end()?;

    let mut n = Numbers::of(lines.next()?, ' ');
    let s = &mut g.stock;
    s.material = n.below(100_000)?;
    for v in &mut s.goods {
        *v = n.below(100_000)?;
    }
    for v in &mut s.guns {
        *v = n.next()?;
    }
    (s.vests, s.medkits) = (n.next()?, n.next()?);
    n.end()?;

    let list = |line: &str| line.split(' ').filter(|p| !p.is_empty()).map(str::to_string).collect::<Vec<_>>();
    g.crew = list(lines.next()?).iter().map(|m| read_member(m)).collect::<Option<_>>()?;
    g.rides = list(lines.next()?).iter().map(|r| {
        let (ride, spot) = r.split_once(':')?;
        Some(Owned { ride: ride.parse().ok().filter(|v| (*v as usize) < RIDES.len())?, spot: read_spot(spot)? })
    }).collect::<Option<_>>()?;
    if let Some(line) = lines.next() {
        let mut parts = line.split(' ');
        g.code = match parts.next()? {
            "-" => None,
            c => Some(c.parse().ok().filter(|c| *c < 10u16.pow(CODE_LENGTH as u32))?),
        };
        for part in parts {
            if let Some(mark) = part.strip_prefix('!') {
                g.plain.push(u32::from_str_radix(mark, 16).ok()?);
            } else if let Some(dark) = part.strip_prefix('~') {
                g.dark = u64::from_str_radix(dark, 16).ok().filter(|d| *d != 0 && d >> PLACES.len() == 0)?;
            } else if part == "+" {
                g.knows_page = true;
            } else {
                g.doors.push(read_door(part)?);
            }
        }
    }
    let fits = g.doors.len() <= DOORS_MAX && g.plain.len() <= PLAIN_MAX;
    if in_a_home {
        // What was placed there has to be placed again.
        (g.things, g.gate) = ([None; THINGS], None);
        g.doors.clear();
    }
    (fits && g.crew.len() <= CREW_MAX && g.rides.len() <= RIDES_MAX && lines.next().is_none()).then_some(g)
}

/// Was the headquarters of this save in a home of the player?
pub fn was_in_a_home(data: &[u8]) -> bool {
    std::str::from_utf8(data).ok().and_then(|t| t.split('\n').nth(3)).is_some_and(|l| l.starts_with("-1 "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::tests::full;

    #[test]
    fn what_is_written_reads_the_same() {
        let mut plain = Gang::new(8);
        plain.settle(Hq { place: 39, pos: [-10.5, 20.25, 3.0] });
        plain.carry = [0.25, 0.5, 0.75];
        let mut coded = plain.clone();
        coded.code = Some(7);
        for g in [Gang::new(77), full(), plain, coded] {
            let text = write_text(&g);
            assert_eq!(read_from(text.as_bytes()), Some(g), "{text}");
        }
    }

    #[test]
    fn the_largest_gang_fits_in_the_save() {
        let mut g = full();
        g.name = "ÁÉÍÓÚÇÃÕÁÉÍÓÚÇÃÕÁÉ".into();
        (g.cash, g.seed) = (999_999_999, u64::MAX);
        let far = Spot { x: -12_345.67, y: -12_345.67, z: 1_234.56, heading: 6.283 };
        (g.things, g.gate) = ([Some(far); THINGS], Some(far));
        g.rides = vec![Owned { ride: 15, spot: Some(far) }; RIDES_MAX];
        let m = Member { name: 25, look: 11, job: Job::Guard, weapon: Some(11), vest: true, xp: 65_535, loyalty: 100, hurt: 720, follows: true, outfit: u32::MAX };
        g.crew = vec![m; CREW_MAX];
        g.code = Some(9999);
        (g.plain, g.dark, g.knows_page) = (vec![u32::MAX; PLAIN_MAX], (1 << PLACES.len()) - 1, true);
        g.doors = vec![Door { id: u64::MAX, pos: [-12_345.67, -12_345.67, 1_234.56], heading: 6.283, width: -1.25, open: true, faces_out: true, was_free: true, by: u32::MAX }; DOORS_MAX];
        g.stock = Stock { material: 240, goods: [240; 3], guns: [255; 12], vests: 255, medkits: 255 };
        let text = write_text(&g);
        assert!(text.len() < LIMIT * 7 / 8, "{} bytes", text.len());
        assert_eq!(read_from(text.as_bytes()), Some(g));
    }

    #[test]
    fn the_saves_from_before_the_outfits_still_read() {
        let m = read_member("3,2,0,-1,0,40,70,0,1").expect("nine numbers");
        assert_eq!((m.outfit, m.follows), (0, true));
        assert_eq!(read_member("3,2,0,-1,0,40,70,0,1,4042322160").map(|m| m.outfit), Some(4_042_322_160));
        assert_eq!(read_member("3,2,0,-1,0,40,70,0,1,x"), None);
        assert_eq!(read_member("3,2,0,-1,0,40,70,0,1,5,5"), None);
    }

    #[test]
    fn the_saves_from_before_the_keypads_still_read() {
        let mut g = full();
        (g.code, g.doors) = (None, Vec::new());
        let text = write_text(&g);
        assert_eq!(text.lines().count(), 12, "nothing new for who has no keypad: the versions of before read it too");
        assert_eq!(read_from(text.as_bytes()), Some(g.clone()));
        g.code = Some(74);
        g.doors = vec![Door { id: 0x6812_AB5A_722A_B8AD, pos: [-475.31, 1230.96, 7.09], heading: 2.356, width: 1.1, open: true, faces_out: true, was_free: false, by: 0 }];
        let of_before = format!("{text}\n74 6812AB5A722AB8AD,-475.31,1230.96,7.09,2.356,1.10,110");
        assert_eq!(write_text(&g), of_before);
        assert_eq!(read_from(of_before.as_bytes()), Some(g.clone()), "nobody is known to have put it there");
        g.doors[0].by = 0x6B8B_4567;
        assert_eq!(write_text(&g), format!("{of_before},6B8B4567"));
        assert_eq!(read_from(write_text(&g).as_bytes()), Some(g));
        for bad in ["", "x", "10000", "-1", "74 1,2,3,010", "74 A,1,2,3,4,1", "74 A,1,2,3,4,1,01", "74 A,1,2,3,4,1,0100", "74 A,1,2,3,4,1,012", "74 A,1,2,3,4,1,010,", "74 A,1,2,3,4,1,010,0", "74 A,1,2,3,4,1,010,X", "74 A,1,2,3,4,1,010,4,4", "74 A,1,2,3,4,1,010,100000000", "74 A,1,2,999999,4,1,010", "74 G,1,2,3,4,1,010", "74  A,1,2,3,4,1,010", "74 A,1,2,3,4,1,010 "] {
            assert_eq!(read_from(format!("{text}\n{bad}").as_bytes()), None, "{bad:?}");
        }
        let nine = " A,1,2,3,4,1,010".repeat(DOORS_MAX + 1);
        assert_eq!(read_from(format!("{text}\n74{nine}").as_bytes()), None);
    }

    #[test]
    fn only_what_somebody_changed_away_from_home_is_written() {
        let mut g = full();
        let (home, away) = (g.hq.unwrap().place, g.owners.iter().enumerate().position(|(i, o)| *o == OURS && i as u8 != g.hq.unwrap().place).unwrap() as u8);
        let at = |place: u8, id: u64, open: bool| {
            let c = turf::of_place(place).center;
            Door { id, pos: [(c[0] * 100.0).round() / 100.0, (c[1] * 100.0).round() / 100.0, (c[2] * 100.0).round() / 100.0], heading: 1.5, width: 1.1, open, faces_out: true, was_free: false, by: 0 }
        };
        g.doors = vec![at(home, 1, false), at(away, 2, false), at(away, 3, true)];
        (g.plain, g.dark) = (vec![0xAB, u32::MAX], 1 << away | 1);
        let read = read_from(write_text(&g).as_bytes()).unwrap();
        assert_eq!(read.doors.iter().map(|d| d.id).collect::<Vec<_>>(), [1, 3], "the other one is found again there");
        assert_eq!((&read.plain, read.dark, read.is_lit(away), read.is_lit(home)), (&g.plain, g.dark, false, true));
        // With only the lights to tell, or only that the player knows the page of the app.
        (g.code, g.doors, g.plain) = (None, Vec::new(), Vec::new());
        let text = write_text(&g);
        assert_eq!(read_from(text.as_bytes()), Some(g.clone()));
        (g.dark, g.knows_page) = (0, true);
        assert_eq!(read_from(write_text(&g).as_bytes()), Some(g));
        let before = text.rsplit_once('\n').unwrap().0;
        for bad in ["- ~", "- ~0", "- ~10000000000", "- ~X", "- !", "- !100000000", "- !X", "- ?1", "- +1", "~1"] {
            assert_eq!(read_from(format!("{before}\n{bad}").as_bytes()), None, "{bad:?}");
        }
        assert_eq!(read_from(format!("{before}\n-{}", " !1".repeat(PLAIN_MAX + 1)).as_bytes()), None);
    }

    /// One stash and one workbench: the first versions had nothing else.
    #[test]
    fn a_save_with_one_stash_gets_the_new_furniture() {
        let mut g = full();
        g.things = [None; THINGS];
        let text = write_text(&g);
        let mut lines: Vec<&str> = text.split('\n').collect();
        lines[6] = "10.00,20.00,3.00,0.000 -5.00,20.00,3.00,1.571 1.00,2.00,3.00,0.500";
        let read = read_from(lines.join("\n").as_bytes()).expect("a save from before");
        let at = |t: Thing| read.spot(t).map(|s| [s.x, s.y, s.z, s.heading].map(|v| (v * 100.0).round() / 100.0));
        assert_eq!(at(Thing::Shelf(0)), Some([10.0, 20.67, 3.0, 0.0]));
        assert_eq!(at(Thing::Drums), Some([12.02, 20.67, 3.0, 0.0]));
        assert_eq!(at(Thing::Bench(0)), Some([-5.34, 20.0, 3.0, 1.57]));
        assert_eq!((read.placed().count(), read.gate.map(|s| s.x)), (3, Some(1.0)));
        assert_eq!((read.cash, &read.stock, read.shelves), (g.cash, &g.stock, g.shelves));
        assert_eq!(read_from(write_text(&read).as_bytes()).map(|g| g.placed().count()), Some(3));
        lines[6] = "- - -";
        assert_eq!(read_from(lines.join("\n").as_bytes()), Some(g), "nothing was placed yet");
        for bad in ["", "-", "- -", "- - - -", "- - - - - - - - - - -", "- - - - - - - - - - - - -", "1,2,3 - -"] {
            lines[6] = bad;
            assert_eq!(read_from(lines.join("\n").as_bytes()), None, "{bad:?}");
        }
    }

    /// Seen in the game: the old owners stood in the headquarters, and shot at the player there.
    #[test]
    fn the_headquarters_is_always_of_the_gang() {
        let mut g = full();
        let hq = g.hq.expect("it has one").place as usize;
        g.owners[hq] = PLACES[hq].owner;
        let read = read_from(write_text(&g).as_bytes()).expect("the rest of the save is fine");
        g.owners[hq] = OURS;
        assert_eq!(read, g);
    }

    /// The headquarters of the first versions could be a home of the player: everything else of the gang stays.
    #[test]
    fn a_headquarters_in_a_home_is_left_behind() {
        let g = full();
        let text = write_text(&g);
        let mut lines: Vec<&str> = text.split('\n').collect();
        lines[3] = "-1 -475.31 1230.96 8.09";
        let old = lines.join("\n");
        let read = read_from(old.as_bytes()).unwrap();
        assert!(was_in_a_home(old.as_bytes()) && !was_in_a_home(text.as_bytes()));
        assert_eq!((read.hq, read.things, read.gate, read.doors.len()), (None, [None; THINGS], None, 0));
        assert_eq!((read.cash, read.crew.len(), read.rides.len(), &read.stock, read.code), (g.cash, g.crew.len(), g.rides.len(), &g.stock, g.code));
        assert_eq!(read_from(write_text(&read).as_bytes()), Some(read));
        for bad in ["-1 1 2", "-1 1 2 3 4", "-1 1 2 x", "40 1 2 3"] {
            lines[3] = bad;
            assert_eq!(read_from(lines.join("\n").as_bytes()), None, "{bad:?}");
        }
    }

    #[test]
    fn a_damaged_text_is_refused_whole() {
        let text = write_text(&full());
        let parts: Vec<&str> = text.split('\n').collect();
        assert_eq!(read_from(b""), None);
        assert_eq!(read_from(&text.as_bytes()[..text.len() - 1]).filter(|g| *g == full()), None);
        for i in 0..parts.len() {
            // A missing line, a doubled one and one with rubbish at the end.
            let without: Vec<&str> = parts.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, p)| *p).collect();
            // Only the last one, of the doors, may be missing: it did not exist before.
            let read = read_from(without.join("\n").as_bytes());
            assert_eq!(read.is_some(), i + 1 == parts.len(), "without line {i}");
            let mut rubbish: Vec<String> = parts.iter().map(|p| p.to_string()).collect();
            rubbish[i] += " |";
            assert_eq!(read_from(rubbish.join("\n").as_bytes()), None, "rubbish in line {i}");
        }
        assert_eq!(read_from(text.replace("vicecrew 1", "vicecrew 2").as_bytes()), None);
    }
}
