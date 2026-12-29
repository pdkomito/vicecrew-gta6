//! What the map says of a place of the gang, line by line, in the card the game has for its own hideouts: whose it is, what
//! it is for, how safe it is, what the gang works with and what is there.

use crate::data::{Kind, FACTIONS, RIDES};
use crate::gang::{Gang, Job, TURF_PER_HOUR};
use crate::lang::t;
use crate::news::dollars;
use crate::places::PLACES;
use crate::tf;
use crate::turf;

/// VISE takes up to these bytes in one text, and the game breaks the line at each of these.
pub const MOST: usize = 255;
const LINE: &str = "~n~";

/// The game's icons for each of the goods, in the order of `GOODS`.
const GOODS_ICONS: [&str; 3] = ["~BLIP_FENCE_ITEM_WEED~", "~BLIP_FENCE_ITEM_PILLS~", "~BLIP_FENCE_ITEM_COCAINE~"];
const CAR: &str = "~BLIP_CAR~";
const MOTORCYCLE: &str = "~BLIP_MOTORCYCLE~";
const GUN: &str = "~BLIP_WEAPON_PISTOL~";

/// How hard it would be to take the place, in the words of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Safety {
    Low,
    Medium,
    High,
}

/// The lines of one card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub about: String,
    /// The money of the place, for when the game has a line above the others.
    pub money: String,
    pub safety: Safety,
    /// The icons of the goods, empty with none.
    pub work: String,
    /// The icons of what is there, empty with nothing.
    pub has: String,
}

/// Who would answer an attack on the place: everyone at the headquarters, only who is on guard elsewhere.
fn defenders(g: &Gang, at_hq: bool) -> usize {
    g.crew.iter().filter(|m| m.is_well() && !m.follows && (at_hq || m.job == Job::Guard)).count()
}

pub fn card(g: &Gang, place: u8) -> Card {
    let at_hq = g.hq.is_some_and(|h| h.place == place);
    let (gang, here) = (format!("~b~{}~b~", g.call()), PLACES[place as usize].title());
    let enemy = |by: u8| format!("~b~{}~b~", FACTIONS[by as usize].title());
    let about = match g.attack.filter(|a| a.place == place) {
        Some(a) if a.here => tf!("{place} is under attack by {enemy}!", enemy = enemy(a.by), place = here),
        Some(a) => tf!("{enemy} will attack {place} in {minutes} game min.", enemy = enemy(a.by), place = here, minutes = a.left),
        None if at_hq && (g.has_place_for(Job::Gather) || g.has_place_for(Job::Sell)) => tf!("{place} is the headquarters of {gang}. The stash is here.", place = here, gang = gang),
        None if at_hq => tf!("{place} is the headquarters of {gang}.", place = here, gang = gang),
        None => tf!("{place} is territory of {gang}. It gives {cash} per day.", place = here, gang = gang, cash = dollars(TURF_PER_HOUR * 24)),
    };
    let money = if at_hq { format!("{}: {}", t("Cash"), dollars(g.cash)) } else { format!("{}: {}", t("Gives per day"), dollars(TURF_PER_HOUR * 24)) };
    let safety = match defenders(g, at_hq) {
        0..=2 => Safety::Low,
        3..=5 => Safety::Medium,
        _ => Safety::High,
    };
    // What is being made, and what is left to sell.
    let makes = |i: usize| g.has_place_for(Job::Make) && g.makes as usize == i && g.working(Job::Make) > 0;
    let work: Vec<&str> = (0..3).filter(|i| makes(*i) || g.stock.goods[*i] > 0).map(|i| GOODS_ICONS[i]).collect();
    let ground = turf::of_place(place);
    let ride = |bike: bool| g.rides.iter().any(|r| (RIDES[r.ride as usize].kind == Kind::Bike) == bike && (at_hq || r.spot.is_some_and(|s| ground.holds([s.x, s.y, s.z]))));
    let armed = at_hq && g.stock.guns.iter().any(|n| *n > 0);
    let has: Vec<&str> = [(CAR, ride(false)), (MOTORCYCLE, ride(true)), (GUN, armed)].into_iter().filter(|h| h.1).map(|h| h.0).collect();
    Card { name: g.call().into(), about, money, safety, work: work.join(" "), has: has.join(" ") }
}

impl Card {
    /// Everything in one text, for the places whose card the game keeps to itself.
    pub fn whole(&self) -> String {
        let (color, level) = match self.safety {
            Safety::Low => ("YELLOW", t("Low")),
            Safety::Medium => ("ORANGE", t("Medium")),
            Safety::High => ("RED", t("High")),
        };
        // An empty line before the numbers, as in the game's own. Here the game writes the mark of the bold instead of using it.
        let mut lines = vec![self.name.to_uppercase(), self.about.replace("~b~", ""), String::new(), format!("{}: ~COLOR_{color}~{level}~s~", t("Security level"))];
        for (name, icons) in [(t("Work"), &self.work), (t("Has"), &self.has)] {
            if !icons.is_empty() {
                lines.push(format!("{name}: {icons}"));
            }
        }
        while lines.len() > 1 && lines.iter().map(String::len).sum::<usize>() + (lines.len() - 1) * LINE.len() > MOST {
            lines.pop();
        }
        lines.join(LINE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gang::{Attack, Hq, Member, Owned, Spot, Thing, NAME_MAX};
    use crate::lang::{speak, Lang};

    fn gang() -> Gang {
        speak(Lang::Brazilian);
        let mut g = Gang::new(1);
        (g.founded, g.name, g.cash) = (true, "Sangue".into(), 12_300);
        g.settle(Hq { place: 16, pos: PLACES[16].pos });
        g
    }

    #[test]
    fn the_card_says_whose_the_place_is_and_what_it_is_for() {
        let mut g = gang();
        let c = card(&g, 16);
        assert_eq!((c.name.as_str(), c.about.as_str()), ("Sangue", "Sound4Sound Studio é a sede da ~b~Sangue~b~."));
        assert!(c.money.starts_with("Caixa: $12"), "{c:?}");
        assert!(!c.whole().contains("~b~") && c.whole().contains("a sede da Sangue."), "only the card of the game takes the bold");
        g.put(Thing::Shelf(0), Some(Spot::default()));
        assert!(card(&g, 16).about.ends_with("O estoque fica aqui."));
        // Another place of theirs, and one that is being attacked.
        assert!(card(&g, 2).about.contains("é território da ~b~Sangue~b~. Rende $") && card(&g, 2).money.starts_with("Rende por dia: $"));
        g.attack = Some(Attack { by: 0, place: 2, left: 45, here: false });
        assert!(card(&g, 2).about.starts_with("~b~Kingfishers~b~ vai atacar") && card(&g, 2).about.contains("45 min"));
        g.attack = Some(Attack { by: 0, place: 2, left: 0, here: true });
        assert!(card(&g, 2).about.ends_with("está sob ataque: ~b~Kingfishers~b~!"));
    }

    #[test]
    fn more_people_make_it_safer() {
        let mut g = gang();
        let person = |job| Member { job, ..g.crew.first().cloned().unwrap_or_else(|| Gang::new(5).candidate(&[]).member) };
        let guard = person(Job::Guard);
        g.crew.clear();
        for n in 0..9 {
            let expected = if n <= 2 { Safety::Low } else if n <= 5 { Safety::Medium } else { Safety::High };
            assert_eq!((card(&g, 16).safety, card(&g, 2).safety), (expected, expected), "with {n}");
            g.crew.push(guard.clone());
        }
        // Who works defends the headquarters, and nothing else.
        g.crew.iter_mut().for_each(|m| m.job = Job::Sell);
        assert_eq!((card(&g, 16).safety, card(&g, 2).safety), (Safety::High, Safety::Low));
        // Who is with the player is not there, and neither is who is hurt.
        g.crew.iter_mut().take(5).for_each(|m| m.follows = true);
        g.crew[5].hurt = 60;
        assert_eq!(card(&g, 16).safety, Safety::Medium);
    }

    #[test]
    fn the_icons_are_the_ones_of_what_there_is() {
        let mut g = gang();
        let c = card(&g, 16);
        assert!(c.work.is_empty() && c.has.is_empty(), "{c:?}");
        g.stock.goods = [10, 0, 2];
        g.stock.guns[4] = 1;
        let of = |kind: Kind| RIDES.iter().position(|r| r.kind == kind).unwrap() as u8;
        let there = turf::of_place(2).center;
        g.rides = vec![Owned { ride: of(Kind::Bike), spot: Some(Spot { x: there[0], y: there[1], z: there[2], heading: 0.0 }) }];
        let c = card(&g, 16);
        assert_eq!(c.work, "~BLIP_FENCE_ITEM_WEED~ ~BLIP_FENCE_ITEM_COCAINE~");
        assert_eq!(c.has, "~BLIP_MOTORCYCLE~ ~BLIP_WEAPON_PISTOL~");
        // The motorcycle is parked at the other place, and the guns are only in the stash.
        assert_eq!(card(&g, 2).has, "~BLIP_MOTORCYCLE~");
        assert!(card(&g, 3).has.is_empty());
        g.rides[0].ride = of(Kind::Car);
        assert!(card(&g, 16).has.starts_with("~BLIP_CAR~ "));
        // What is on the bench counts too, with someone to make it.
        (g.stock.goods, g.makes) = ([0; 3], 1);
        g.put(Thing::Bench(0), Some(Spot::default()));
        assert!(card(&g, 16).work.is_empty());
        g.crew = vec![Member { job: Job::Make, follows: false, hurt: 0, ..Gang::new(5).candidate(&[]).member }];
        assert_eq!(card(&g, 16).work, "~BLIP_FENCE_ITEM_PILLS~");
    }

    #[test]
    fn the_card_fits_whatever_the_name_and_the_numbers() {
        for lang in [Lang::English, Lang::Brazilian] {
            speak(lang);
            let mut g = Gang::new(1);
            (g.founded, g.name, g.cash) = (true, "ÇÃÇÃÇÃÇÃÇÃÇÃÇÃÇÃÇÃ".into(), 9_999_999);
            assert_eq!(g.name.chars().count(), NAME_MAX);
            (g.stock.material, g.stock.goods) = (200, [200; 3]);
            for i in 0..PLACES.len() as u8 {
                g.settle(Hq { place: i, pos: PLACES[i as usize].pos });
                g.put(Thing::Drums, Some(Spot::default()));
                for place in [i, (i + 1) % 40] {
                    for attack in [None, Some(Attack { by: 1, place, left: 180, here: false })] {
                        g.attack = attack;
                        let c = card(&g, place);
                        for line in [&c.name, &c.about, &c.money, &c.work, &c.has] {
                            assert!(line.len() <= MOST, "{} {line}", line.len());
                        }
                        let text = c.whole();
                        assert!(text.len() <= MOST && text.matches(LINE).count() >= 3, "{} {text}", text.len());
                    }
                }
            }
        }
    }
}
