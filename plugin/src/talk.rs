//! The group of the gang in the game's own phone: a contact, a conversation with what the crew says and the orders as
//! ready answers. If VISE does not offer one of these, the group goes on inside the app.

use crate::bridge::Bridge;
use vicecrew_core::gang::{Gang, Order};
use vicecrew_core::lang::plural;
use vicecrew_core::news::Line;

/// The game's conversation takes texts up to this size.
const LONGEST: usize = 255;
/// Seconds between questions about the answer the player chose.
const EACH: f64 = 0.25;
/// Tries to make the contact, one every five seconds.
const TRIES: u32 = 12;

#[derive(Default)]
pub struct Talk {
    contact: Option<u32>,
    /// What the phone shows now: name, line under it and the answers.
    shown: (String, String, String),
    tries: u32,
    due: f64,
    poll_at: f64,
    /// Said before the contact existed.
    waiting: Vec<Line>,
    answers: bool,
}

/// The start of a text that fits in this many bytes, without breaking a letter.
fn cut(text: &str, most: usize) -> &str {
    let mut n = text.len().min(most);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    &text[..n]
}

/// The answers, one per line, in the order of `Order::ALL`.
fn answers() -> String {
    Order::ALL.map(|o| cut(o.text(), 63).to_string()).join("\n")
}

impl Talk {
    /// Every frame. The order the player chose in the phone.
    pub fn tend(&mut self, p: &Bridge, now: f64, g: &Gang, picture: u64) -> Option<Order> {
        if !g.founded || picture == 0 {
            return None;
        }
        if now >= self.due {
            self.due = now + if self.contact.is_some() { 1.0 } else { 5.0 };
            self.keep(p, g, picture);
        }
        let who = self.contact.filter(|_| self.answers && now >= self.poll_at)?;
        self.poll_at = now + EACH;
        if p.sms_opened(who) {
            self.shown.2.clear();
            self.due = now;
        }
        let chosen = Order::ALL.get(p.sms_chosen(who)?).copied()?;
        // The answers leave with the choice: they go back at the next turn.
        self.shown.2.clear();
        self.due = now;
        p.log_line(&format!("order from the phone: {chosen:?}"));
        Some(chosen)
    }

    fn keep(&mut self, p: &Bridge, g: &Gang, picture: u64) {
        let name = cut(g.call(), 63).to_string();
        let under = plural("{n} person|{n} people", g.crew.len());
        if self.contact.is_none() {
            if self.tries >= TRIES {
                return;
            }
            self.tries += 1;
        }
        if self.contact.is_none() || (&self.shown.0, &self.shown.1) != (&name, &under) {
            let is_new = self.contact.is_none();
            let Some(who) = p.contact(self.contact.unwrap_or(0), &name, &under, picture) else {
                if self.tries == TRIES {
                    p.log_line("the phone did not take the group as a contact; it goes on inside the app");
                }
                return;
            };
            self.contact = Some(who);
            (self.shown.0, self.shown.1) = (name, under);
            if is_new {
                p.log_line(&format!("group on the phone: contact {who}, on attempt {}", self.tries));
                p.sms_clear(who);
                for l in std::mem::take(&mut self.waiting) {
                    self.send(p, &l);
                }
            }
        }
        let list = if g.crew.is_empty() { String::new() } else { answers() };
        if let Some(who) = self.contact.filter(|_| list != self.shown.2) {
            self.answers = p.sms_answers(who, &list) || list.is_empty();
            p.log_once(0x950 + self.answers as u64, &format!("answers of the group on the phone: {}", self.answers));
            self.shown.2 = list;
        }
    }

    fn send(&mut self, p: &Bridge, l: &Line) {
        let Some(who) = self.contact else { return };
        let text = if l.who.is_empty() { l.text.clone() } else { format!("{}: {}", l.who, l.text) };
        let ok = p.sms(who, cut(&text, LONGEST), l.who.is_empty());
        p.log_once(0x952 + ok as u64, &format!("message in the group on the phone: {ok}"));
        // The game only keeps the answers of a conversation that is already on the list: they go again after a message.
        self.shown.2.clear();
    }

    /// Something was said in the group.
    pub fn say(&mut self, p: &Bridge, l: &Line) {
        if self.contact.is_some() {
            self.send(p, l);
        } else if self.tries < TRIES {
            self.waiting.push(l.clone());
            if self.waiting.len() > 12 {
                self.waiting.remove(0);
            }
        }
    }
    /// The notice of a message, with the sound of the phone. False when it has to go another way.
    pub fn ring(&self, p: &Bridge, l: &Line, picture: u64) -> bool {
        self.contact.is_some_and(|who| p.sms_notice(who, &self.shown.0, &l.who, cut(&l.text, LONGEST), picture))
    }

    /// Another save, or the language changed: starts again.
    pub fn restart(&mut self, p: &Bridge) {
        if let Some(who) = self.contact {
            p.sms_clear(who);
            p.sms_answers(who, "");
        }
        *self = Talk { contact: self.contact, ..Default::default() };
    }
    /// The conversation is only taken off the list while VISE lets the mod call the game; the contact always leaves.
    pub fn close(&mut self, p: &Bridge, in_tick: bool) {
        if let Some(who) = self.contact.take() {
            if in_tick {
                p.sms_answers(who, "");
                p.sms_clear(who);
            }
            p.contact_remove(who);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_cut_between_letters() {
        assert_eq!(cut("ação", 3), "a\u{e7}");
        assert_eq!(cut("ação", 2), "a");
        assert_eq!(cut("abc", 255), "abc");
        let list = answers();
        assert_eq!(list.lines().count(), Order::ALL.len());
        assert!(list.lines().all(|l| (1..=63).contains(&l.len())));
    }
}
