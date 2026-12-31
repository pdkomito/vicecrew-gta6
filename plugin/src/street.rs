//! What of the gang goes on in the world, frame by frame: people, things, vehicles, fights and icons.

use crate::bare::Bare;
use crate::bridge::{mm3_64, Id, V3};
use crate::cast::{Actor, Seen, Who};
use crate::crew::{find, key_of, Alert, Player};
use crate::doors::{Leaf, Untouched, Walker, KEYPAD};
use crate::focus::{Choice, Someone, REACH};
use crate::furniture;
use crate::game::Mod;
use crate::glass::in_hand;
use crate::heist::{POLICE, SECURITY};
use crate::lights::switch_near;
use crate::lines::Line;
use crate::marks::{Look, Mark};
use crate::pocket::Opened;
use crate::prompts::{distance, Target, Wanted};
use crate::props::until;
use crate::voice::Moment;
use crate::war::{from_edge, guards_near, End, Side, War, GUARDS, HERE};
use crate::world::Kind;
use vicecrew_core::card::card;
use vicecrew_core::data::{LOOKS, OURS};
use vicecrew_core::gang::{Door, Gang, Job, Order, Owned, DOORS_MAX};
use vicecrew_core::keypad::Then;
use vicecrew_core::lang::t;
use vicecrew_core::menu::Screen;
use vicecrew_core::news::{job_name, News};
use vicecrew_core::places::PLACES;
use vicecrew_core::{tf, turf};

/// Meters from where the things of the headquarters appear and disappear, and how close the buttons exist.
const PROPS_COME: f32 = 45.0;
const PROPS_LEAVE: f32 = 55.0;
const PROMPT: f32 = 12.0;
/// Within these meters of the player only one piece of furniture has its button, because they all answer to the same key: the
/// closest one, and the one that already had it until another is this much closer.
const ALONE: f32 = 2.5;
const STAYS: f32 = 0.3;
/// Meters around the crown of a place in which nobody has a dot of their own on the map.
const OVER_THE_CROWN: f32 = 15.0;
/// The mark at the end of the route.
const WAY: u32 = 70;
/// Seconds the gang holds a place before the rules say how the attack ended, when the player is not there.
const HOLDS: f64 = 60.0;
/// The guards of the game stop minding the player within these meters of the ground of the gang or of a partner.
const FRIENDS: f32 = 70.0;
/// Meters around the player where whoever comes after them counts, and seconds each one does after being seen at it.
const AFTER: f32 = 60.0;
const GRUDGE: f64 = 5.0;
/// Seconds the gang answers after the last shot: in the street, and in a robbery.
const ANSWERS: f64 = 8.0;
const ANSWERS_HOT: f64 = 20.0;
/// Meters from the player at which who comes after them is about to lay hands on them. The gang does not wait for it:
/// with someone holding the player, nobody dares to fire.
const GRABS: f32 = 5.0;
/// Lines about why the gang answered, in the log of one session.
const ANSWERS_SAID: u32 = 60;
/// The game's own button to give up, how long it has to be held (a tap is something else), and how long it counts.
const SURRENDER: u32 = 0xDB8D_69B8;
const LONG_PRESS: f64 = 0.4;
const GAVE_UP: f64 = 30.0;
/// A piece of furniture this close to the player has the keys that the lines of a door use too.
const AT_PIECE: f32 = 1.8;
/// Seconds who put the first keypad has to choose the code, and after how many it no longer matters if the keypad shows.
const CHOOSES: f64 = 20.0;
const SHOWS: f64 = 6.0;
/// Seconds from the third wrong code to the shock, with the camera back behind the player, and until looking at how it went.
const SHOCKS: f64 = 0.25;
const SHOCKED: f64 = 0.4;
/// Seconds after a fight in which the guards of the place are still in it, and in which one who changed sides is watched.
const HEATED: f64 = 30.0;
const WATCHED: f64 = 10.0;

/// A guard of the game who is on the side of the gang while the place is.
pub struct Turned {
    h: Id,
    /// The side they were on before.
    was: u32,
    place: u8,
    /// Until when they may still be in the fight of before.
    until: f64,
}

impl Mod {
    /// The gang keeps away from the missions of the story: nobody of the mod is around, and time does not pass for it.
    pub(crate) fn tend_mission(&mut self) {
        if !Self::turn(self.now, &mut self.mission_due, 1.0) {
            return;
        }
        let on = self.p.on_mission();
        if on == self.on_mission {
            return;
        }
        self.on_mission = on;
        self.p.log_line(if on { "a mission started: the gang waits" } else { "the mission is over: the gang is back" });
        if on {
            self.end_war_by_rules();
            self.leave_world(false);
        }
    }

    /// Nobody of the mod in the world. `forget` when the game itself already took everyone away.
    pub(crate) fn leave_world(&mut self, forget: bool) {
        if let Some(mut w) = self.war.take() {
            w.hide_objective(&self.p);
        }
        self.alone = None;
        self.target = None;
        self.angry.clear();
        self.grudges.clear();
        self.answers_until = 0.0;
        self.gave_up_until = 0.0;
        self.engaged = false;
        self.crew.brawl = None;
        self.heist.forget();
        self.recruits.forget();
        (self.choosing, self.shock) = (None, None);
        self.bare.leave(&self.p);
        self.lights.leave(&self.p);
        if forget {
            self.bare = Bare::default();
            self.crew.forget();
            self.cast.forget(self.now);
            self.cars.forget();
            self.marks.forget();
            self.official.forget(&self.p);
            self.wardrobe.forget();
            self.props.forget(self.now);
            self.doors.forget();
            self.way = None;
            self.swept = false;
        } else {
            self.crew.leave(self.now);
            self.cast.erase_all(&self.p, self.now);
        }
    }

    pub(crate) fn tend_world(&mut self, who: Id, pos: V3, interior: i32, places: bool) {
        let now = self.now;
        if let (Some(_), Some(g)) = (self.icon, &self.gang) {
            self.marks.prepare(&self.p, now, g.rgb(), g.on_map());
        }
        self.tend_group();
        for (who, outfit) in self.wardrobe.tend(&self.p, now, &self.cast, places) {
            self.remember(who, outfit);
        }
        if self.on_mission || self.gang.as_ref().is_none_or(|g| !g.founded) {
            if places {
                self.stop_the_way();
                self.marks.sync(&self.p, now, &[]);
                self.official.sync(&self.p, now, None, None, |_| false);
                self.placards.tend(&self.p, now, None, |_| false);
                self.prompts.sync(&self.p, now, Vec::new());
                self.props.want(now, Vec::new());
                self.cast.send_strays_away(&self.p, now);
            }
            self.bare.settle_debts(&self.p, now, |_| false);
            self.lights.leave(&self.p);
            self.props.tend(&self.p, now, who, interior, pos);
            self.crew.sweep(&self.p, now);
            self.focus.rest(&self.p, now);
            self.lines.tend(&self.p, now, &[]);
            self.doors.rest(&self.p, now);
            return;
        }
        self.sweep_leftovers(who, pos);
        if places {
            self.check_rides();
        }
        let car = Some(who).filter(|h| self.p.in_vehicle(*h)).map(|h| self.p.vehicle_of(h));
        let player = Player { h: who, pos, interior, driving: car.is_some(), car: car.flatten() };
        for s in self.cast.tend(&self.p, now, pos) {
            self.hear(s);
        }
        self.tend_fights(player);
        let targets = self.targets();
        let home = self.gang.as_ref().and_then(|g| Some(g.hq?.place));
        let alert = match &self.war {
            Some(w) if w.side == Side::Defend && home == Some(w.place) => Alert::AllHands,
            Some(_) => Alert::Fight,
            None if targets.is_empty() => Alert::Calm,
            None => Alert::Answer,
        };
        if let Some(g) = &mut self.gang {
            self.cars.tend(&self.p, now, &g.rides, pos);
            self.crew.tend(&self.p, now, g, &mut self.cast, player, alert, self.cars.seller());
            if !targets.is_empty() {
                self.crew.fight(&self.p, now, g, &self.cast, &targets);
            }
            if self.heist.play(&self.p, now, g, &self.cast, &mut self.crew, &player, alert == Alert::Calm) {
                self.save_at = 0.0;
                self.repaint = true;
            }
            if self.recruits.tend(&self.p, now, g, &mut self.cast, pos) {
                self.p.subtitle(t("Nobody around here wants to join. Try another street."), 5000);
            }
        }
        if let Some(g) = &self.gang {
            self.bare.tend(&self.p, now, g, &self.cast, &player);
            self.lights.tend(&self.p, now, g, pos);
        }
        self.calm_the_guards(who, pos);
        self.follow_the_way(pos);
        self.tend_doors(player);
        if places {
            let inside = self.gang.as_ref().and_then(|g| turf::rooms(g, pos, interior));
            if let (Some(g), Ok(dress)) = (&self.gang, self.marks.dress()) {
                self.official.sync(&self.p, now, dress, inside, |i| g.owners[i] == OURS);
                self.placards.tend(&self.p, now, Some(g), |i| self.official.wears(i));
            }
            let marks = self.marks_now(inside);
            self.marks.sync(&self.p, now, &marks);
            let mut wanted = if self.idle() { self.prompts_here(player) } else { Vec::new() };
            if !wanted.is_empty() && self.has_phone(player.h) {
                wanted.clear();
            }
            self.prompts.sync(&self.p, now, wanted);
        }
        if self.idle() {
            if let Some(target) = self.prompts.pressed(&self.p) {
                self.pressed(target, who, pos);
            }
        }
        // The people close by, for who the player faces with the button to aim held.
        let near = if self.idle() { self.people_here(player) } else { Vec::new() };
        if let Some(choice) = self.focus.tend(&self.p, now, pos, &near) {
            self.asked(choice, who, pos);
        }
        if Self::turn(now, &mut self.props_due, 0.25) {
            self.want_props(pos);
        }
        self.props.tend(&self.p, now, who, interior, pos);
    }

    /// The order chosen in the phone's own conversation.
    fn tend_group(&mut self) {
        let Some(g) = &mut self.gang else { return };
        if let Some(order) = self.talk.tend(&self.p, self.now, g, self.icon.map_or(0, |i| i.key_hash)) {
            self.menu.follow_order(order, g);
            if order != Order::Report {
                self.crew.nobody_waits();
            }
            self.repaint = true;
            self.save_at = 0.0;
        }
    }

    /// What was said goes to the phone's own conversation too.
    pub(crate) fn tell_the_phone(&mut self) {
        for l in std::mem::take(&mut self.menu.outbox) {
            self.talk.say(&self.p, &l);
        }
    }

    /// Says it in the group and, what cannot wait, as a message that rings.
    pub(crate) fn announce(&mut self, news: Vec<News>) {
        let Some(g) = &self.gang else { return };
        let icon = self.icon.map_or(0, |i| i.key_hash);
        // A whole night can bring many: only the last ones ring.
        let urgent = news.iter().filter(|n| n.is_urgent()).count();
        let mut rang = 0;
        for n in &news {
            let line = n.line(g);
            self.p.log_line(&format!("news: {n:?}"));
            match n {
                News::Fell(_) | News::Died(_) => self.crew.voices.tell(self.now, Moment::Down),
                News::Taken { .. } | News::Held { .. } | News::Finished(_) => self.crew.voices.tell(self.now, Moment::Win),
                News::Lost { .. } | News::Robbed { .. } | News::Failed(_) => self.crew.voices.tell(self.now, Moment::Loss),
                _ => {}
            }
            if n.is_urgent() {
                rang += 1;
                if rang + 2 > urgent && !self.talk.ring(&self.p, &line, icon) {
                    self.p.notify(g.call(), &format!("{}: {}", line.who, line.text), icon);
                }
            }
            self.menu.hear(line);
        }
        if news.is_empty() {
            return;
        }
        let was_open = self.menu.screen().is_some();
        if news.iter().any(|n| matches!(n, News::Died(_) | News::Left(_))) {
            self.menu.someone_left(g);
        } else if news.iter().any(|n| matches!(n, News::Fell(_))) {
            self.menu.someone_fell(g);
        }
        if was_open && self.menu.screen().is_none() {
            // The page was of someone who is gone.
            self.close();
            self.is_releasing = true;
        }
        self.repaint = true;
        self.save_at = 0.0;
        self.dot();
    }

    /// People a previous load of the mod left in the game: on the player's side, made by a script and with the looks
    /// of the crew. Once, as soon as the player is in the world.
    fn sweep_leftovers(&mut self, who: Id, pos: V3) {
        if std::mem::replace(&mut self.swept, true) {
            return;
        }
        let side = self.p.side_of(who);
        let looks: Vec<u64> = LOOKS.iter().map(|l| mm3_64(l.model)).collect();
        let mut n = 0;
        for h in self.p.everything(Kind::Person, pos, 150.0) {
            if h != who && looks.contains(&self.p.model_of(h)) && self.p.side_of(h) == side && self.p.is_of_script(h) {
                if let Some(at) = self.p.pos(h) {
                    self.crew.left_by(self.now, at);
                }
                self.p.erase_person(h);
                n += 1;
            }
        }
        if n > 0 {
            self.p.log_line(&format!("{n} people from a previous load of the mod taken out"));
        }
    }

    /// The outfit someone came with the first time: from now on it is theirs.
    fn remember(&mut self, who: Who, outfit: u32) {
        match who {
            Who::Member(key) => {
                let Some(g) = &mut self.gang else { return };
                if let Some(i) = find(g, key) {
                    g.crew[i].outfit = outfit;
                    self.save_at = 0.0;
                }
            }
            Who::Candidate(n) => self.recruits.wears(n, outfit),
            Who::Enemy(_) => {}
        }
    }

    /// What happened to someone the mod put in the world.
    fn hear(&mut self, s: Seen) {
        let who = match s {
            Seen::Arrived(w) | Seen::Died(w) | Seen::Gone(w) | Seen::Failed(w) => w,
        };
        if let (Seen::Arrived(_), Some(a)) = (s, self.cast.get(who)) {
            let known = match who {
                Who::Member(key) => self.gang.as_ref().and_then(|g| Some(g.crew[find(g, key)?].outfit)),
                Who::Candidate(_) => Some(0),
                Who::Enemy(_) => None,
            };
            if let Some(outfit) = known {
                self.wardrobe.arrived(self.now, a.h, a.model, outfit);
            }
            // The model may be of a gang of the game, whose name would show in place of theirs.
            if let (Who::Candidate(_), Some(player)) = (who, self.p.player_ped()) {
                self.p.take_side(a.h, self.p.side_of(player));
            }
        }
        match who {
            Who::Member(key) => {
                match s {
                    Seen::Arrived(_) => {}
                    Seen::Failed(_) => self.crew.refused(self.now, key),
                    Seen::Gone(_) => self.crew.lost(self.now, key),
                    Seen::Died(_) => {
                        self.crew.lost(self.now, key);
                        let Some(g) = &mut self.gang else { return };
                        if let Some(i) = find(g, key) {
                            let news = g.fell(i);
                            self.announce(news);
                        }
                    }
                }
            }
            Who::Candidate(n) => {
                if !matches!(s, Seen::Arrived(_)) {
                    self.recruits.drop_one(n);
                }
            }
            Who::Enemy(_) => {
                if let Some(w) = &mut self.war {
                    w.hear(&self.p, s);
                }
            }
        }
    }

    // Fights -----------------------------------------------------------------------------------------------------------

    fn tend_fights(&mut self, player: Player) {
        let down = self.p.is_dead(player.h);
        // The police keeps out of a fight between gangs.
        if (self.war.is_some() || self.now < self.heated_until) && Self::turn(self.now, &mut self.police_due, 0.5) && self.p.is_wanted(player.h) {
            self.p.call_off_the_police(player.h);
            self.p.log_once(0x966, "the police was called off the fight");
        }
        if let Some(a) = self.attack_here() {
            let fighting = self.war.as_ref().is_some_and(|w| w.side == Side::Defend && w.place == a.place);
            if fighting {
                self.alone = None;
            } else if self.war.is_none() && !down && from_edge(a.place, player.pos) < HERE {
                let Some(g) = &self.gang else { return };
                self.war = Some(War::new(&self.p, self.now, Side::Defend, a.by, a.place, g));
                self.crew.alarm();
                self.alone = None;
                // Nobody fights behind a screen: the phone, as in the game, can stay.
                if !self.on_phone() && !self.idle() {
                    self.close();
                }
            } else if self.now - *self.alone.get_or_insert(self.now) > HOLDS {
                self.alone = None;
                self.p.log_line(&format!("the attack on {} is decided without the player", PLACES[a.place as usize].name));
                let news = self.gang.as_mut().map_or(Vec::new(), |g| g.fight_alone());
                self.announce(news);
            }
        } else {
            self.alone = None;
        }
        let Some(w) = &mut self.war else {
            self.help_the_player(player);
            return;
        };
        self.grudges.clear();
        self.crew.brawl = None;
        if let Some(end) = w.tend(&self.p, self.now, &mut self.cast, (player.h, player.pos), down) {
            self.end_war(end);
        }
    }

    fn end_war(&mut self, end: End) {
        let Some(mut w) = self.war.take() else { return };
        w.close(&self.p, self.now, &mut self.cast);
        self.heated_until = self.now + HEATED;
        let Some(g) = &mut self.gang else { return };
        let news = match (w.side, end) {
            (Side::Defend, End::Won) => g.end_attack(true),
            (Side::Defend, End::Lost) => g.end_attack(false),
            (Side::Defend, End::Left) => g.fight_alone(),
            (Side::Attack, End::Won) => g.take(w.place),
            (Side::Attack, _) => g.failed(w.place),
        };
        for m in &g.crew {
            // It can end on a loading screen, with everybody already gone.
            if let Some(a) = self.cast.get(Who::Member(key_of(m))).filter(|a| self.p.exists(a.h) && !self.p.is_down(a.h)) {
                self.p.set_health(a.h, self.p.max_health(a.h));
            }
        }
        self.p.log_line(&format!("{:?} of {}: {end:?}", w.side, PLACES[w.place as usize].name));
        self.announce(news);
    }

    /// The fight cannot go on: a loading screen, or a mission.
    pub(crate) fn end_war_by_rules(&mut self) {
        if self.war.is_some() {
            self.end_war(End::Left);
        }
    }

    /// Who comes after the player, or after someone who goes with them, becomes a target of the whole group: the guards of a
    /// place of another gang at once, and anyone else as soon as they shoot, aim, tell the player to give up, or get close
    /// enough to lay hands on somebody. The police is no different, until the player gives up. Who has surrendered never
    /// counts.
    fn help_the_player(&mut self, player: Player) {
        self.heist.track(&player);
        let gives_up = self.p.is_held(SURRENDER) && (self.heist.is_hot() || self.p.is_wanted(player.h));
        self.giving_up = gives_up.then(|| self.giving_up.unwrap_or(self.now));
        if self.giving_up.is_some_and(|since| self.now - since >= LONG_PRESS) {
            // It is up to the player: nobody fires because of the arrest they asked for.
            if self.now > self.gave_up_until {
                self.p.log_line("the player gives up, and the gang lets them be arrested");
            }
            (self.gave_up_until, self.answers_until, self.target, self.engaged) = (self.now + GAVE_UP, 0.0, None, false);
        }
        if !Self::turn(self.now, &mut self.target_due, 0.5) {
            return;
        }
        if self.target.is_some_and(|(h, until)| self.now > until || !self.p.exists(h) || self.p.is_down(h) || self.p.has_surrendered(h)) {
            self.target = None;
        }
        let had = !self.angry.is_empty();
        self.angry.clear();
        self.crew.brawl = None;
        if self.gang.as_ref().is_none_or(|g| g.followers() == 0) {
            self.grudges.clear();
            self.engaged = false;
            return self.end_heist();
        }
        if let Some(news) = self.heist.look(&self.p, self.now, &player, &self.cast) {
            self.announce(vec![news]);
        }
        let (p, now, hot) = (&self.p, self.now, self.heist.is_hot());
        let side = p.side_of(player.h);
        let Some(g) = &self.gang else { return };
        let abroad = (0..PLACES.len() as u8).any(|i| g.owners[i as usize] != OURS && from_edge(i, player.pos) < FRIENDS);
        if abroad {
            self.angry = guards_near(p, &self.cast, (player.h, player.pos), |h, _| p.is_fighting(h, player.h));
        }
        let fires = p.is_shooting(player.h);
        if fires {
            // Nobody gives up with a gun going off in their hand.
            self.gave_up_until = 0.0;
        }
        let quiet = now < self.gave_up_until;
        self.engaged &= hot || p.is_wanted(player.h);
        // The game often says nobody is in a fight in the middle of the shots: each one counts for a while.
        let along: Vec<Actor> = self.crew.along(&self.cast).map(|x| x.1).collect();
        let holder = p.who_holds(player.h);
        for h in p.everything(Kind::Person, player.pos, AFTER) {
            if h == player.h || self.cast.is_ours(h) || abroad && GUARDS.contains(&p.side_of(h)) {
                continue;
            }
            let of_group = |h: Id| p.is_in_a_fight(h) && (along.iter().any(|m| p.is_after(h, m.h)) || self.engaged && p.side_of(h) == POLICE);
            if holder != Some(h) && !p.is_after(h, player.h) && !of_group(h) {
                continue;
            }
            match self.grudges.iter_mut().find(|x| x.0 == h) {
                Some(x) => x.1 = now + GRUDGE,
                None => self.grudges.push((h, now + GRUDGE)),
            }
        }
        // Of who is no longer in the game nothing can be asked.
        self.grudges.retain(|(h, until)| now < *until && p.exists(*h) && p.side_of(*h) != side && !p.is_down(*h) && !p.has_surrendered(*h));
        let health = p.health(player.h);
        let hurt = health < std::mem::replace(&mut self.player_health, health);
        let mut why = [(fires, "the player fires"), (hurt && !quiet, "the player was hit")].into_iter().find(|x| x.0).map(|x| x.1);
        let (mut grabs, mut police) = (Vec::new(), 0);
        for (h, _) in &self.grudges {
            let Some(at) = p.pos(*h) else { continue };
            let (is_police, close) = (p.side_of(*h) == POLICE, distance(at, player.pos) < GRABS);
            police += is_police as usize;
            if p.is_shooting(*h) {
                why = Some("someone fires");
            }
            if quiet {
                continue;
            }
            // Whoever has their hands on the player, or is about to.
            let (holds, arrests) = (holder == Some(*h), p.is_arresting(*h));
            if holds || close && (arrests || p.is_brawling(*h)) {
                grabs.push(*h);
                why = why.or(Some(if holds { "someone holds the player" } else { "someone is about to lay hands on the player" }));
            }
            // In a vehicle the police comes after without aiming, and once it was answered there is no way back.
            let chases = is_police && (self.engaged || hot && player.car.is_some());
            why = why.or([(arrests, "someone tells the player to give up"), (p.is_aiming(*h), "someone aims"), (close, "someone gets close"), (chases, "the police comes after")]
                .into_iter().find(|x| x.0).map(|x| x.1));
        }
        if let Some(why) = why.filter(|_| !self.grudges.is_empty()) {
            self.answers_until = now + if hot { ANSWERS_HOT } else { ANSWERS };
            self.engaged |= police > 0;
            if !had && self.answers_said < ANSWERS_SAID {
                self.answers_said += 1;
                p.log_line(&format!("{} people after the player, {police} of the police: {why}, and the gang answers", self.grudges.len()));
            }
        }
        if now < self.answers_until {
            // First of all whoever has their hands on the player. Nobody fires at who is that close: the hands do it.
            self.crew.brawl = grabs.first().copied().filter(|h| !p.is_armed(*h));
            self.angry.extend(self.grudges.iter().filter(|x| grabs.is_empty() || grabs.contains(&x.0)).filter_map(|(h, _)| Some(Actor { who: Who::Enemy(0), h: *h, model: 0, pos: p.pos(*h)? })));
        }
        if !had && !self.angry.is_empty() {
            self.crew.alarm();
        }
        if !fires {
            return;
        }
        // In a robbery there are people around who have nothing to do with it.
        let counts = |h: Id| !hot || self.grudges.iter().any(|x| x.0 == h) || [SECURITY, POLICE].contains(&p.side_of(h));
        let shot = p.aimed_at().filter(|h| *h != player.h && p.exists(*h) && !self.cast.is_ours(*h) && p.side_of(*h) != side && !p.has_surrendered(*h) && counts(*h));
        if let Some(h) = shot {
            if self.target.is_none() {
                self.crew.alarm();
            }
            self.target = Some((h, now + 12.0));
        }
    }
    /// Nobody has a part in it anymore.
    fn end_heist(&mut self) {
        if let Some(news) = self.heist.end(&self.p, self.now) {
            self.announce(vec![news]);
        }
    }

    fn targets(&self) -> Vec<Actor> {
        if let Some(w) = &self.war {
            return w.enemies(&self.cast);
        }
        let shot = self.target.filter(|(h, _)| self.p.exists(*h)).and_then(|(h, _)| Some(Actor { who: Who::Enemy(0), h, model: 0, pos: self.p.pos(h)? }));
        self.angry.iter().copied().filter(|a| self.p.exists(a.h)).chain(shot).collect()
    }

    /// The game's own guards of the places of a partner take the player's side: the ones of the places of the gang leave,
    /// see `bare`. Proved in the game: the side alone is not enough, they also have to stop answering to what happens around.
    fn calm_the_guards(&mut self, who: Id, pos: V3) {
        if !Self::turn(self.now, &mut self.guards_due, 0.5) {
            return;
        }
        // The fight one was already in goes on after the change of sides: it stops with the task.
        let (now, p) = (self.now, &self.p);
        let gang = self.gang.as_ref();
        let ours = |o: u8| gang.is_some_and(|g| o == OURS || (o as usize) < g.partners.len() && g.partners[o as usize]);
        self.converted.retain(|x| {
            if !p.exists(x.h) || p.is_down(x.h) {
                return false;
            }
            // The place is not of the gang nor of a partner anymore: they are as the game had them.
            if !gang.is_some_and(|g| ours(g.owners[x.place as usize])) {
                p.take_side(x.h, x.was);
                p.stay_alert(x.h);
                p.log_once(0x9A0 + x.place as u64, &format!("the guards of {} go back to their own side", PLACES[x.place as usize].name));
                return false;
            }
            if now < x.until && p.is_fighting(x.h, who) {
                p.stop_task(x.h);
            }
            true
        });
        let Some(g) = gang else { return };
        let of_a_partner = |i: &u8| g.owners[*i as usize] != OURS && ours(g.owners[*i as usize]);
        let Some(place) = (0..PLACES.len() as u8).find(|i| of_a_partner(i) && from_edge(*i, pos) < FRIENDS) else { return };
        let side = self.p.side_of(who);
        if side == 0 {
            return;
        }
        let mut n = 0;
        for h in self.p.everything(Kind::Person, pos, 60.0) {
            let was = self.p.side_of(h);
            if h == who || self.cast.is_ours(h) || !GUARDS.contains(&was) || self.p.is_down(h) || self.cast.is_expected(&self.p, h) {
                continue;
            }
            self.p.take_side(h, side);
            self.p.stay_calm(h);
            // Whoever is quiet goes on with the gesture they were in.
            if self.now < self.heated_until || self.p.is_fighting(h, who) {
                self.p.stop_task(h);
            }
            self.converted.push(Turned { h, was, place, until: self.now + WATCHED });
            n += 1;
        }
        if n > 0 {
            self.p.log_once(0x970 + place as u64, &format!("{n} guards of {} are with the gang now", PLACES[place as usize].name));
        }
    }

    // Things, icons and buttons ----------------------------------------------------------------------------------------

    fn want_props(&mut self, pos: V3) {
        let Some(g) = &self.gang else { return };
        let near = g.placed().map(|(_, s)| until(s, pos)).chain(g.doors.iter().map(|d| distance(d.pos, pos))).fold(f32::MAX, f32::min);
        let far = if self.with_props { PROPS_LEAVE } else { PROPS_COME };
        self.with_props = near < far;
        let hand = self.placing.as_ref();
        // The keypads come first: the player may be about to use one.
        let mut wanted = if self.with_props { self.doors.props(pos, far) } else { Vec::new() };
        for (thing, at) in g.placed().filter(|(t, _)| self.with_props && hand.is_none_or(|h| h.thing != *t)) {
            wanted.extend(furniture::of(g, thing, at, false));
        }
        if let Some(h) = hand {
            wanted.extend(furniture::of(g, h.thing, h.spot, true));
        }
        if !wanted.is_empty() || !self.props.is_blank() {
            self.props.want(self.now, wanted);
        }
    }

    /// Inside a place of the gang the map shows its rooms: the crown and the ones who are not there in person would be in the
    /// middle of them.
    fn marks_now(&self, inside: Option<usize>) -> Vec<Mark> {
        let Some(g) = &self.gang else { return Vec::new() };
        // Where the icon of the game has the crown, it is the only one.
        let alone = |i: &usize| g.owners[*i] == OURS && inside != Some(*i) && !self.official.keeps(*i);
        let mut v: Vec<Mark> = (0..PLACES.len()).filter(alone)
            .map(|i| Mark { key: i as u32, look: Look::Crown, pos: turf::door(i as u8), name: card(g, i as u8).whole() }).collect();
        if let Some(a) = g.attack {
            v.push(Mark { key: 60, look: Look::Goal, pos: turf::door(a.place), name: tf!("Attack on {place}", place = PLACES[a.place as usize].title()) });
        }
        if let Some(to) = self.way.as_ref().map(|w| w.to) {
            let name = PLACES.iter().find(|p| p.pos[..2] == to[..2]).map_or_else(|| t("Headquarters").into(), |p| p.title());
            v.push(Mark { key: WAY, look: Look::Goal, pos: to, name });
        }
        // Who goes with the player has the icon of the companions of the story. The mod moves it: the game does not stick an
        // icon to a person for it.
        v.extend(self.crew.along(&self.cast).filter_map(|(key, a)| {
            Some(Mark { key: 0x200 + key as u32, look: Look::Friend, pos: a.pos, name: g.crew[find(g, key)?].call().into() })
        }));
        let is_seen = |key: u16, at: [f32; 3]| inside.is_none_or(|i| !turf::of_place(i as u8).holds(at)) || self.cast.get(Who::Member(key)).is_some();
        // Over the crown they would only keep the pointer away from it, and from the card of the place.
        let is_apart = |at: [f32; 3]| (0..PLACES.len()).filter(|i| g.owners[*i] == OURS && inside != Some(*i)).all(|i| {
            let crown = turf::door(i as u8);
            (crown[0] - at[0]).hypot(crown[1] - at[1]) > OVER_THE_CROWN
        });
        v.extend(self.crew.at_work(g, &self.cast).into_iter().filter(|x| is_seen(x.0, x.2) && is_apart(x.2)).filter_map(|(key, job, pos)| {
            let m = &g.crew[find(g, key)?];
            Some(Mark { key: 0x200 + key as u32, look: Look::Work(job), pos, name: format!("{} · {}", m.call(), job_name(job)) })
        }));
        v.extend(self.recruits.marks());
        v.extend(self.war.iter().flat_map(War::marks));
        v
    }

    fn prompts_here(&mut self, player: Player) -> Vec<Wanted> {
        let was = self.lit.take();
        let Some(g) = &self.gang else { return Vec::new() };
        if self.war.is_some() || player.driving {
            return Vec::new();
        }
        let closest = furniture::closest(g, player.pos).filter(|x| x.1 < ALONE);
        let kept = was.and_then(|t| Some((t, furniture::away(t, g.spot(t)?, player.pos)))).filter(|x| x.1 < ALONE && closest.is_some_and(|c| x.1 < c.1 + STAYS));
        // By the handle of a door that can take a keypad. It has the same key too.
        let door = self.to_fit(g, player.pos).map(|l| l.at(l.width * 0.9, if l.is_faced(player.pos) { 0.12 } else { -0.12 }, 1.05));
        let lit = kept.or(closest).filter(|x| door.is_none_or(|d| x.1 < distance(d, player.pos)));
        let mut v: Vec<Wanted> = g.placed().filter(|(t, s)| (ALONE..PROMPT).contains(&furniture::away(*t, *s, player.pos)) || lit.is_some_and(|x| x.0 == *t))
            .map(|(t, s)| Wanted { target: Target::Piece(t), pos: furniture::button(t, s), text: g.name_of(t).to_uppercase() }).collect();
        if let Some(pos) = door.filter(|_| lit.is_none()) {
            v.push(Wanted { target: Target::Fit, pos, text: t("PUT A KEYPAD HERE").into() });
        }
        self.lit = lit.map(|x| x.0);
        v
    }
    /// The door next to the player that can take a keypad, if there is none with one closer: both answer to the same key. An
    /// unlocked door only takes one from the phone.
    fn to_fit(&self, g: &Gang, pos: V3) -> Option<Leaf> {
        let b = self.doors.bare().filter(|b| (b.is_locked || b.leaf.is_garage()) && g.doors.len() < DOORS_MAX)?;
        self.doors.at(pos).is_none_or(|(_, l)| b.leaf.away(pos) < l.away(pos)).then_some(b.leaf)
    }
    fn pressed(&mut self, target: Target, who: Id, pos: V3) {
        self.p.log_line(&format!("prompt {target:?} pressed"));
        match target {
            Target::Piece(thing) => self.open(Screen::Piece(thing), who, pos),
            Target::Fit => {
                let (_, text) = self.fit_keypad(who, pos);
                self.p.subtitle(text, 5000);
            }
        }
    }

    // The doors and the lights of the places of the gang ---------------------------------------------------------------

    fn tend_doors(&mut self, player: Player) {
        let Some(g) = &self.gang else { return };
        let walkers: Vec<Walker> = self.cast.here().iter().filter_map(|a| match a.who {
            Who::Member(key) => Some(Walker { pos: a.pos, follows: g.crew[find(g, key)?].follows }),
            _ => None,
        }).collect();
        self.doors.close_halls(self.now, |q| turf::at(g, q).is_some());
        self.doors.tend(&self.p, self.now, player.h, player.pos, &g.doors, &walkers);
        let area = turf::at(g, player.pos).map(|i| turf::of_place(i as u8));
        let calm = (self.idle() || self.menu.screen() == Some(Screen::Doors)) && self.war.is_none() && area.is_some();
        self.doors.look_for_bare(&self.p, self.now, player.h, player.pos, &g.doors, calm && !player.driving, |q| area.is_some_and(|a| a.holds(q)));
        if calm {
            let found = self.doors.survey(&self.p, self.now, player.h, player.pos, &g.doors, &g.plain, |q| area.is_some_and(|a| a.holds(q)));
            self.give_keypads(found, player.pos);
        }
        let mut lines = self.lines_here(player);
        if !lines.is_empty() && self.has_phone(player.h) {
            lines.clear();
        }
        if let Some(line) = self.lines.tend(&self.p, self.now, &lines) {
            self.use_door(line, player);
        }
        self.choose_the_code(player);
        self.tend_shock(player);
    }

    /// With the phone in the hand of the player, their keys are for what it shows, also in the apps of the game and of others.
    fn has_phone(&self, who: Id) -> bool {
        self.p.phone_open() || in_hand(&self.p, who)
    }

    /// The doors to the street come with a keypad, and locked. The code is chosen the first time somebody needs it.
    fn give_keypads(&mut self, found: Vec<Untouched>, pos: V3) {
        let Some(g) = &mut self.gang else { return };
        for Untouched { leaf: l, was_locked, inside, twin } in found {
            if [l.door, twin].iter().any(|d| g.plain.contains(&Door::mark(*d))) {
                continue;
            }
            let door = Door { id: l.door, pos: l.pos, heading: l.heading, width: l.width, open: false, faces_out: inside.map_or_else(|| l.faces_out(&self.p, &[], pos), |q| !l.is_faced(q)), was_free: !was_locked, by: 0 };
            if g.fit(door) {
                self.p.log_line(&format!("a keypad of its own for door {:016X} at {:.2}, {:.2}, {:.2}; it was locked: {was_locked}", l.door, l.pos[0], l.pos[1], l.pos[2]));
                self.doors.soon();
                (self.save_at, self.props_due, self.repaint) = (0.0, 0.0, true);
            }
        }
    }

    /// What can be done with the door or the switch the player is at, in the order it shows.
    fn lines_here(&self, player: Player) -> Vec<(Line, &'static str)> {
        let Some(g) = &self.gang else { return Vec::new() };
        if !self.idle() || self.is_releasing || self.war.is_some() || player.driving || self.focus.is_showing() || self.shock.is_some() {
            return Vec::new();
        }
        let at_door = self.doors.at(player.pos);
        if let Some((place, far)) = switch_near(g, player.pos).filter(|s| at_door.is_none_or(|(_, l)| s.1 < l.away(player.pos))) {
            let at_piece = furniture::closest(g, player.pos).is_some_and(|x| x.1 < AT_PIECE && x.1 < far);
            let text = if g.is_lit(place) { t("Turn the lights off") } else { t("Turn the lights on") };
            return if at_piece || self.lit.is_some() || self.to_fit(g, player.pos).is_some() { Vec::new() } else { vec![(Line::Lights(place), text)] };
        }
        let Some((n, l)) = at_door else { return Vec::new() };
        let Some(d) = g.doors.get(n) else { return Vec::new() };
        let at_piece = furniture::closest(g, player.pos).is_some_and(|(_, far)| far < AT_PIECE && far < l.away(player.pos));
        if at_piece || self.to_fit(g, player.pos).is_some() {
            return Vec::new();
        }
        let i = n as u8;
        let mut v = Vec::new();
        if !self.doors.lets_through(n) {
            v.push((Line::Open(i), t("Open")));
        }
        v.push(if d.open { (Line::KeepClosed(i), t("Keep closed")) } else { (Line::KeepOpen(i), t("Keep open")) });
        if d.is_of(self.p.character()) {
            v.push((Line::TakeOff(i), t("Remove the keypad")));
        }
        v
    }
    /// From the street, what is locked asks for the code, unless the door is open for somebody. And nothing is locked without
    /// a code to open it.
    pub(crate) fn use_door(&mut self, line: Line, player: Player) {
        let Some(g) = &mut self.gang else { return };
        let (Line::Open(i) | Line::KeepOpen(i) | Line::KeepClosed(i) | Line::TakeOff(i) | Line::Lights(i)) = line;
        if line == Line::Lights(i) {
            g.switch_lights(i);
            self.lights.soon();
            self.p.log_line(&format!("a switch at {}: lights {}", PLACES[i as usize].name, if g.is_lit(i) { "on" } else { "off" }));
            (self.save_at, self.repaint) = (0.0, true);
            return;
        }
        let n = i as usize;
        let Some(d) = g.doors.get(n).copied() else { return };
        let outside = self.doors.is_outside(&g.doors, n, player.pos);
        self.p.log_line(&format!("door {}: {line:?} from the {}; it was kept {}", n + 1, if outside { "street" } else { "inside" }, if d.open { "open" } else { "closed" }));
        let then = match line {
            Line::Open(_) => Then::Pass,
            Line::KeepOpen(_) => Then::KeepOpen,
            Line::KeepClosed(_) => Then::KeepClosed,
            Line::TakeOff(_) => {
                if d.is_of(self.p.character()) && g.take_off(n) {
                    self.doors.soon();
                    (self.save_at, self.props_due, self.repaint) = (0.0, 0.0, true);
                }
                return;
            }
            Line::Lights(_) => return,
        };
        let locked = outside && !d.open && !self.doors.lets_through(n);
        let without_code = then == Then::KeepClosed && g.code.is_none();
        if (locked || without_code) && self.doors.pad(n, player.pos).is_some() {
            self.open_keypad(i, then, player.h, player.pos);
        } else {
            self.follow_the_code(i, then);
        }
    }
    /// The code was right, or nobody asked for it.
    pub(crate) fn follow_the_code(&mut self, i: u8, then: Then) {
        let Some(d) = self.gang.as_mut().and_then(|g| g.doors.get_mut(i as usize)) else { return };
        match then {
            Then::Choose => return,
            Then::Pass => {}
            Then::KeepOpen => d.open = true,
            Then::KeepClosed => d.open = false,
        }
        if then == Then::KeepClosed {
            self.doors.shut(self.now, i as usize);
        } else {
            self.doors.pass(self.now, i as usize, false);
        }
        self.save_at = 0.0;
        self.repaint = true;
    }
    /// Who put the first keypad chooses the code, as soon as it is on the wall.
    fn choose_the_code(&mut self, player: Player) {
        let Some((i, since)) = self.choosing else { return };
        let (n, waited) = (i as usize, self.now - since);
        let lacks = self.gang.as_ref().is_some_and(|g| g.code.is_none() && n < g.doors.len());
        if !lacks || waited > CHOOSES || self.doors.leaf(n).is_some_and(|l| !l.is_close(player.pos)) {
            self.choosing = None;
            return;
        }
        if !self.idle() || self.is_releasing || player.driving || self.war.is_some() {
            return;
        }
        let Some(q) = self.doors.pad(n, player.pos) else { return };
        if self.props.is_ready_at(KEYPAD, q.pos) || waited > SHOWS {
            self.choosing = None;
            self.open_keypad(i, Then::Choose, player.h, player.pos);
        }
    }

    /// Three wrong codes in a row.
    pub(crate) fn start_shock(&mut self, door: u8) {
        self.shock = Some((self.now + SHOCKS, Some(door)));
    }
    /// The shock takes a quarter of the health there can be, and never the last of it.
    fn tend_shock(&mut self, player: Player) {
        let Some((_, door)) = self.shock.filter(|s| self.now >= s.0) else { return };
        let Some(i) = door else {
            self.shock = None;
            self.p.log_line(&format!("after the shock the player is stunned: {}, with health {}", self.p.is_stunned(player.h), self.p.health(player.h)));
            return;
        };
        self.shock = Some((self.now + SHOCKED, None));
        let (health, most) = (self.p.health(player.h), self.p.max_health(player.h));
        if health <= 0 || self.p.is_dead(player.h) {
            return;
        }
        let left = (health - most / 4).max(most / 20).clamp(1, health);
        if let Some(q) = self.doors.pad(i as usize, player.pos) {
            self.p.stun(q.front(0.12), [player.pos[0], player.pos[1], player.pos[2] + 0.2]);
        }
        self.p.shake_the_pad(500, 220);
        self.p.set_health(player.h, left);
        // Nobody of the gang has to answer to this.
        self.player_health = left;
        self.p.log_line(&format!("three wrong codes in a row: the keypad shocks the player, health from {health} to {left} of {most}"));
    }
    /// A keypad for the door next to the player: whether it went there, and what to tell them.
    pub(crate) fn fit_keypad(&mut self, who: Id, pos: V3) -> (bool, &'static str) {
        let Some(g) = &mut self.gang else { return (false, t("Not now")) };
        if self.doors.bare().is_none() || g.doors.len() >= DOORS_MAX {
            return (false, t("Not now"));
        }
        let Some(b) = self.doors.can_fit(&self.p, who, pos) else {
            self.p.log_line("no flat wall next to this door for a keypad");
            return (false, t("There is no wall next to this door for a keypad"));
        };
        let l = b.leaf;
        if g.doors.iter().any(|d| d.id == l.door) {
            return (false, t("Not now"));
        }
        self.p.log_line(&format!("a keypad for door {:016X} at {:.2}, {:.2}, {:.2}; it was locked: {}", l.door, l.pos[0], l.pos[1], l.pos[2], b.is_locked));
        let ours: Vec<V3> = g.placed().map(|(_, s)| [s.x, s.y, s.z]).collect();
        // The first one starts over with the code.
        if g.doors.is_empty() {
            g.code = None;
        }
        // Until somebody says otherwise, anyone goes through.
        let fits = g.fit(Door {
            id: l.door, pos: l.pos, heading: l.heading, width: l.width, open: true, faces_out: l.faces_out(&self.p, &ours, pos), was_free: !b.is_locked, by: self.p.character(),
        });
        if !fits {
            return (false, t("This place already has twelve"));
        }
        let first = g.code.is_none();
        if first {
            self.choosing = Some((g.doors.len() as u8 - 1, self.now));
        }
        self.save_at = 0.0;
        self.props_due = 0.0;
        self.doors.soon();
        self.repaint = true;
        (true, if first { t("Keypad in place. Now choose the code") } else { t("Keypad in place. It has the code of the others") })
    }

    /// Who the player can ask something of, and what.
    fn people_here(&self, player: Player) -> Vec<Someone> {
        let Some(g) = &self.gang else { return Vec::new() };
        // In a robbery the button to aim is to aim.
        if self.war.is_some() || player.driving || self.heist.is_on() {
            return Vec::new();
        }
        let mut v: Vec<Someone> = self.recruits.near(player.pos).collect();
        v.extend(self.crew.to_talk(&self.cast, player.pos, REACH).into_iter().filter_map(|(key, a)| {
            let m = &g.crew[find(g, key)?];
            let along = if m.follows { t("Stay here") } else { t("Come with me") };
            Some(Someone { h: a.h, pos: a.pos, name: m.call().into(), options: vec![(Choice::Follow(key), along.into()), (Choice::Talk(key), t("Talk").into())] })
        }));
        v
    }
    fn asked(&mut self, choice: Choice, who: Id, pos: V3) {
        match choice {
            Choice::Hire(n) => self.hire(n),
            Choice::Follow(key) => {
                let Some(g) = &mut self.gang else { return };
                let Some(i) = find(g, key) else { return };
                let yes = !g.crew[i].follows;
                g.follow(i, yes);
                let took = g.crew[i].follows == yes;
                self.p.log_line(&format!("{} was asked to {}: {took}", g.crew[i].call(), if yes { "come" } else { "stay" }));
                if let Some(a) = self.cast.get(Who::Member(key)).filter(|_| !yes) {
                    self.crew.wait_here(g, key, a.pos, pos);
                }
                if !took {
                    self.p.subtitle(if g.crew[i].is_well() { t("Four people already go with you") } else { t("Hurt people cannot do this") }, 4000);
                }
                self.save_at = 0.0;
                self.repaint = true;
            }
            Choice::Talk(key) => {
                if let Some(i) = self.gang.as_ref().and_then(|g| find(g, key)) {
                    if let Some(a) = self.cast.get(Who::Member(key)) {
                        self.p.turn_to(a.h, (-(pos[0] - a.pos[0])).atan2(pos[1] - a.pos[1]));
                    }
                    self.open(Screen::Talk(i as u8), who, pos);
                }
            }
        }
    }

    fn hire(&mut self, n: u8) {
        let (Some(c), Some(g)) = (self.recruits.offer(n).cloned(), &mut self.gang) else { return };
        let before = g.clone();
        let key = key_of(&c.member);
        self.menu.balances = self.pocket.balances(&self.p, self.now);
        let mut pocket = Opened { p: &self.p, pocket: &mut self.pocket, now: self.now, before: &before };
        if !self.menu.hire(c, g, &mut pocket) {
            let said = self.menu.message.take();
            self.p.log_line(&format!("nobody was hired: {:?}", said.as_ref().map(|m| &m.text)));
            if let Some(m) = said {
                self.p.subtitle(&m.text, 4000);
            }
            return;
        }
        // Comes along right away, if there is room next to the player: see `follow.rs`.
        if let Some(i) = find(g, key) {
            g.follow(i, true);
            self.p.log_line(&format!("{} joined the gang: {} people", g.crew[i].call(), g.crew.len()));
        }
        self.crew.joined(key);
        self.recruits.hired(n, &mut self.cast);
        self.save_at = 0.0;
        self.repaint = true;
        self.dot();
    }

    /// Someone of the gang takes the sold vehicle away.
    pub(crate) fn sell_vehicle(&mut self, owned: Owned) {
        let driver = self.gang.as_ref().and_then(|g| {
            let mut free: Vec<_> = g.crew.iter().filter(|m| !m.follows).filter_map(|m| Some((m.job != Job::Idle, self.cast.get(Who::Member(key_of(m)))?.h))).collect();
            free.sort_by_key(|x| x.0);
            free.first().map(|x| x.1)
        });
        let taken = self.cars.sell(&self.p, self.now, &owned, driver);
        self.p.log_line(&format!("vehicle sold; someone drives it away: {taken}"));
    }

    /// The route leaves the map when the player gets there.
    fn follow_the_way(&mut self, pos: V3) {
        let icon = self.marks.id_of(WAY);
        if self.way.as_mut().is_some_and(|w| !w.tend(&self.p, self.now, pos, icon)) {
            self.way = None;
        }
    }
    pub(crate) fn stop_the_way(&mut self) {
        if let Some(w) = self.way.take() {
            w.clear(&self.p);
        }
    }
}
