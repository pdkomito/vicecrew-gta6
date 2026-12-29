//! The character's wallet. The game does the math a few frames after the request: until then its balance is the old
//! one, and touching it again could charge twice. If the payment does not go through, everything goes back to how it
//! was before the button press.

use crate::bridge::{Bridge, BUCKME, WALLET};
use vicecrew_core::gang::Gang;
use vicecrew_core::menu::{Wallet, Refusal, Balances};

const MAXIMUM: i64 = 999_999_999;

struct Pending {
    old: i64,
    new: i64,
    until: f64,
    backup: Box<Gang>,
}

#[derive(Default)]
pub struct Pocket {
    pending: Option<Pending>,
    /// How much BuckMe had before the debit, how much left it and until when the game may still not have done the
    /// math.
    debit: Option<(i64, i64, f64)>,
}

/// The pocket during a button press, with a copy of what was there before it.
pub struct Opened<'a> {
    pub p: &'a Bridge,
    pub pocket: &'a mut Pocket,
    pub now: f64,
    pub before: &'a Gang,
}

impl Pocket {
    pub fn balance(&self, p: &Bridge) -> Option<i64> {
        match &self.pending {
            Some(e) => Some(e.new),
            None => p.bucket(WALLET, 0),
        }
    }

    /// What the screen shows. Empty is what the game did not answer.
    pub fn balances(&mut self, p: &Bridge, now: f64) -> Balances {
        let mut buckme = p.bucket(BUCKME, 0);
        if let Some((before, value, until)) = self.debit {
            if buckme == Some(before) && now < until {
                buckme = Some(before - value);
            } else {
                p.log_once(0x411, &format!("money: BuckMe went from {before} to {buckme:?} after paying {value}"));
                self.debit = None;
            }
        }
        let wallet = self.balance(p);
        p.log_once(0x410, &format!("money: the screen shows wallet {wallet:?} and BuckMe {buckme:?}"));
        Balances { wallet, buckme }
    }

    /// The game has not confirmed the last payment yet.
    pub fn is_waiting(&self) -> bool {
        self.pending.is_some()
    }

    pub fn forget(&mut self) {
        self.pending = None;
        self.debit = None;
    }

    /// Checks whether the game did the math. Returns the earlier state if it did not go through.
    pub fn verify(&mut self, p: &Bridge, now: f64) -> Option<Box<Gang>> {
        let e = self.pending.as_ref()?;
        let balance = p.bucket(WALLET, 0)?;
        if balance == e.new {
            p.log_once(0x400, &format!("money: the game confirmed, from {} to {}", e.old, e.new));
            self.pending = None;
        } else if now > e.until {
            let e = self.pending.take()?;
            p.log_line(&format!("money: expected {} and the game has {balance}", e.new));
            if balance == e.old {
                return Some(e.backup);
            }
        }
        None
    }
}

impl Opened<'_> {
    fn handle_input(&mut self, balance: i64, checksum: i64) -> Result<(), Refusal> {
        let new = self.p.bucket(WALLET, checksum);
        if new != Some(balance + checksum) {
            self.p.log_line(&format!("money: asked for {checksum} on top of {balance} and the game answered {new:?}"));
            return Err(Refusal::Busy);
        }
        self.pocket.pending = Some(Pending { old: balance, new: balance + checksum, until: self.now + 2.0, backup: Box::new(self.before.clone()) });
        Ok(())
    }
    fn is_free(&mut self) -> Result<i64, Refusal> {
        if self.pocket.pending.is_some() {
            return Err(Refusal::Busy);
        }
        self.p.bucket(WALLET, 0).ok_or(Refusal::Busy)
    }
}

impl Wallet for Opened<'_> {
    fn balance(&mut self) -> Option<i64> {
        self.pocket.balance(self.p)
    }
    fn charge(&mut self, value: i64) -> Result<(), Refusal> {
        let balance = self.is_free()?;
        if value <= 0 {
            return Ok(());
        }
        if balance >= value {
            return self.handle_input(balance, -value);
        }
        let before = self.p.bucket(BUCKME, 0);
        match self.p.debit_bank(value) {
            v if v == value => {
                self.pocket.debit = before.map(|a| (a, value, self.now + 2.0));
                self.p.log_line(&format!("money: {value} paid with BuckMe"));
                Ok(())
            }
            v if v < 0 => Err(Refusal::Busy),
            _ => Err(Refusal::NoMoney),
        }
    }
    fn receive(&mut self, value: i64) -> Result<(), Refusal> {
        let balance = self.is_free()?;
        if value <= 0 {
            return Ok(());
        }
        if balance + value > MAXIMUM {
            return Err(Refusal::Busy);
        }
        self.handle_input(balance, value)
    }
}
