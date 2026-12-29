//! What happens in the gang, and how the crew tells it: a message in the group and, for what cannot wait, a notice.

use crate::data::{faction_name, FACTIONS};
use crate::gang::{Gang, Job, Order, Report, HURT};
use crate::lang::{plural, t};
use crate::places::PLACES;
use crate::tf;

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Joined(&'static str),
    Left(&'static str),
    Died(&'static str),
    /// Hurt in a fight.
    Fell(&'static str),
    Healed(&'static str),
    LevelUp { name: &'static str, level: u32 },
    Jumped { name: &'static str, by: u8, lost: u32 },
    Full,
    Dry,
    NoRoom,
    NothingToSell,
    Day { report: Report, wages: i64 },
    /// How many went without pay.
    Unpaid(usize),
    Threat { by: u8, place: u8, minutes: i64 },
    Arrived { by: u8, place: u8 },
    Held { by: u8, place: u8 },
    Robbed { by: u8, cash: i64 },
    Lost { by: u8, place: u8 },
    Taken { place: u8, loot: i64 },
    Failed(u8),
    /// A gang has no place left.
    Finished(u8),
    Bought(&'static str),
    /// What the gang picked up in a robbery of the player.
    Haul(i64),
}

/// $1,234
pub fn dollars(v: i64) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut s = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            s.push(',');
        }
        s.push(d);
    }
    format!("{}${s}", if v < 0 { "-" } else { "" })
}

/// A message of the group.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Empty when it is the player's.
    pub who: String,
    pub text: String,
}

/// How many messages the group keeps.
pub const KEEPS: usize = 12;

impl News {
    /// Goes out as a notice of the game too, and not only in the group.
    pub fn is_urgent(&self) -> bool {
        matches!(self, News::Died(_) | News::Fell(_) | News::Unpaid(_) | News::Threat { .. } | News::Arrived { .. } | News::Held { .. } | News::Robbed { .. }
            | News::Lost { .. } | News::Taken { .. } | News::Failed(_) | News::Left(_))
    }

    /// Who tells it: the one it is about, or someone who works with it.
    pub fn teller(&self, g: &Gang) -> String {
        // Nobody writes in the group from the ground: with everyone hurt, it is the gang that says it.
        let of = |job: Job| g.crew.iter().find(|m| m.works(job)).or(g.crew.iter().find(|m| m.is_well())).map_or(g.call(), |m| m.call()).to_string();
        match self {
            News::Joined(n) | News::Left(n) | News::Healed(n) | News::LevelUp { name: n, .. } | News::Jumped { name: n, .. } => n.to_string(),
            News::Full => of(Job::Gather),
            News::Dry | News::NoRoom => of(Job::Make),
            News::NothingToSell => of(Job::Sell),
            News::Threat { .. } | News::Arrived { .. } | News::Held { .. } | News::Robbed { .. } | News::Lost { .. } => of(Job::Guard),
            _ => of(Job::Idle),
        }
    }

    pub fn text(&self) -> String {
        let place = |p: u8| PLACES[p as usize].title();
        let gang = |f: u8| faction_name(f, "");
        match self {
            News::Joined(_) => t("I'm in. Tell me what to do.").into(),
            News::Left(_) => t("No pay, no work. I'm out.").into(),
            News::Died(n) => tf!("They killed {name}.", name = n),
            News::Fell(n) => tf!("{name} got shot: back in {hours} h, or sooner with a medkit.", name = n, hours = HURT / 60),
            News::Healed(_) => t("I'm good again. Back to work.").into(),
            News::LevelUp { level, .. } => tf!("I'm getting better at this. Level {level} now.", level = level),
            News::Jumped { by, lost, .. } => match lost {
                0 => tf!("{gang} jumped me. I'm hurt.", gang = gang(*by)),
                n => tf!("{gang} jumped me and took {lost} from the load. I'm hurt.", gang = gang(*by), lost = n),
            },
            News::Full => t("The stash is full of material. No room for more.").into(),
            News::Dry => t("We're out of material. Can't make anything.").into(),
            News::NoRoom => t("The shelves are full of product. We need to sell or get another shelf.").into(),
            News::NothingToSell => t("Nothing left to sell.").into(),
            News::Day { report: r, wages } => {
                let first = tf!("Today: {gathered} gathered, {made} made, {sold} sold.", gathered = r.gathered, made = r.made, sold = r.sold);
                let second = tf!("Came in {income}, wages {wages}.", income = dollars(r.income + r.turf), wages = dollars(*wages));
                format!("{first} {second}")
            }
            News::Unpaid(n) => plural("The gang has no cash: {n} person went without pay.|The gang has no cash: {n} people went without pay.", *n),
            News::Threat { by, place: p, minutes } => tf!("{gang} will hit {place}. We have about {hours} h.", gang = gang(*by), place = place(*p), hours = (minutes + 59) / 60),
            News::Arrived { by, place: p } => tf!("{gang} showed up at {place}!", gang = gang(*by), place = place(*p)),
            News::Held { by, place: p } => tf!("We held {place}. {gang} ran.", place = place(*p), gang = gang(*by)),
            News::Robbed { by, cash } => tf!("{gang} hit the headquarters: they took product, material and {cash}.", gang = gang(*by), cash = dollars(*cash)),
            News::Lost { by, place: p } => tf!("We lost {place} to {gang}.", place = place(*p), gang = gang(*by)),
            News::Taken { place: p, loot } => tf!("{place} is ours. There was {loot} in there.", place = place(*p), loot = dollars(*loot)),
            News::Failed(p) => tf!("We couldn't take {place}.", place = place(*p)),
            News::Finished(f) => tf!("{gang} lost their last place. They're done.", gang = FACTIONS[*f as usize].title()),
            News::Haul(cash) => tf!("We got {cash} out of there. It's in the gang's cash.", cash = dollars(*cash)),
            News::Bought(what) => tf!("We got the {vehicle}. Tell us where to park it.", vehicle = what),
        }
    }

    pub fn line(&self, g: &Gang) -> Line {
        Line { who: self.teller(g), text: self.text() }
    }
}

impl Order {
    /// What the player writes in the group. The game's own conversation takes up to 63 bytes in each.
    pub fn text(self) -> &'static str {
        t(match self {
            Order::Follow => "Come with me",
            Order::Back => "Back to your work",
            Order::All(Job::Gather) => "Everyone gathers material",
            Order::All(Job::Make) => "Everyone makes product",
            Order::All(Job::Sell) => "Everyone sells",
            Order::All(Job::Guard) => "Everyone guards",
            Order::All(Job::Idle) => "Take the day off",
            Order::Report => "How are we doing?",
        })
    }

    /// The answer, after the order was followed.
    pub fn answer(self, g: &Gang) -> String {
        if g.crew.is_empty() {
            return t("There is nobody in the gang yet.").into();
        }
        match self {
            Order::Follow => match g.followers() {
                0 => t("Nobody can go now.").into(),
                n => plural("{n} on the way to you.|{n} on the way to you.", n),
            },
            Order::Back => t("Back to it.").into(),
            Order::All(job) => g.lacks_for(job).unwrap_or_else(|| t("On it.")).into(),
            Order::Report => {
                let first = tf!("Cash {cash}. Material {material}, product {goods}.", cash = dollars(g.cash), material = g.stock.material, goods = g.goods());
                let r = g.today;
                let second = tf!("Today: {gathered} gathered, {made} made, {sold} sold.", gathered = r.gathered, made = r.made, sold = r.sold);
                format!("{first} {second}")
            }
        }
    }
}

/// What someone with this job does, in a sentence.
pub fn job_does(job: Job) -> &'static str {
    match job {
        Job::Idle => t("Stays around the headquarters"),
        Job::Gather => t("Brings material to the stash"),
        Job::Make => t("Turns material into product at the workbench"),
        Job::Sell => t("Sells the product and brings the money"),
        Job::Guard => t("Defends the headquarters and the territories"),
    }
}

/// The name of a job, as the crew's page shows it.
pub fn job_name(job: Job) -> &'static str {
    t(match job {
        Job::Idle => "Off duty",
        Job::Gather => "Gathers material",
        Job::Make => "Makes product",
        Job::Sell => "Sells",
        Job::Guard => "Guards",
    })
}

// `t` above takes the text from a `match`: these marks let the test of the translations find them.
#[allow(dead_code)]
const MARKED: [&str; 13] = {
    use crate::lang::n;
    [
        n("Come with me"), n("Back to your work"), n("Everyone gathers material"), n("Everyone makes product"), n("Everyone sells"), n("Everyone guards"),
        n("Take the day off"), n("How are we doing?"), n("Off duty"), n("Gathers material"), n("Makes product"), n("Sells"), n("Guards"),
    ]
};

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::gang::Member;
    use crate::lang::{speak, Lang};

    /// One of each, with the longest names.
    pub fn every() -> Vec<News> {
        let r = Report { gathered: 1234, made: 1234, sold: 1234, income: 123_456, turf: 24_000 };
        vec![
            News::Joined("Keisha"), News::Left("Keisha"), News::Died("Keisha"), News::Fell("Keisha"), News::Healed("Keisha"), News::LevelUp { name: "Keisha", level: 5 },
            News::Jumped { name: "Keisha", by: 1, lost: 5 }, News::Jumped { name: "Keisha", by: 7, lost: 0 }, News::Full, News::Dry, News::NoRoom,
            News::NothingToSell, News::Day { report: r, wages: 8_000 }, News::Unpaid(1), News::Unpaid(12),
            News::Threat { by: 1, place: 33, minutes: 120 }, News::Arrived { by: 1, place: 33 }, News::Held { by: 1, place: 33 },
            News::Robbed { by: 1, cash: 1_234_567 }, News::Lost { by: 1, place: 33 }, News::Taken { place: 33, loot: 8_000 }, News::Failed(33),
            News::Finished(1), News::Bought("Gauntlet Hellfire"),
        ]
    }

    #[test]
    fn whoever_fell_does_not_write_it() {
        let mut g = Gang::new(1);
        g.name = "Sangue".into();
        let one = |name: u8| Member { name, look: 0, job: Job::Gather, weapon: None, vest: false, xp: 0, loyalty: 50, hurt: 0, follows: false, outfit: 0 };
        g.crew = vec![one(0), one(1)];
        g.crew[0].hurt = HURT;
        let (down, well) = (g.crew[0].call(), g.crew[1].call());
        assert_ne!(down, well);
        for news in [News::Fell(down), News::Taken { place: 2, loot: 100 }, News::Failed(2), News::Dry] {
            assert_eq!(news.teller(&g), well);
        }
        // Nobody on their feet.
        g.crew[1].hurt = HURT;
        assert_eq!(News::Fell(well).teller(&g), "Sangue");
    }

    #[test]
    fn every_message_fits_in_the_games_conversation() {
        let g = Gang::new(1);
        for lang in [Lang::English, Lang::Brazilian] {
            speak(lang);
            for n in every() {
                let l = n.line(&g);
                assert!(!l.text.is_empty() && l.text.len() <= 255 && !l.text.contains(['{', '\n']), "{lang:?}: {}", l.text);
                assert!(!l.who.is_empty() && l.who.len() <= 63);
            }
            for o in Order::ALL {
                assert!((1..=63).contains(&o.text().len()), "{lang:?}: {}", o.text());
                assert!((1..=255).contains(&o.answer(&g).len()));
            }
        }
    }

    #[test]
    fn money_reads_like_in_the_game() {
        assert_eq!([0, 999, 1_000, 1_234_567, -5_000].map(dollars), ["$0", "$999", "$1,000", "$1,234,567", "-$5,000"]);
    }
}
