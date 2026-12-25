//! Local partners. Each brings something to a project and wants a promise kept by a date.
//!
//! * the city's business office pays a grant, and wants jobs
//! * the small business center finds and prepares new owners, and wants low-cost starter shops
//! * the community lender lends to owners who are short of money, and wants long leases
//! * the Main Street group brings events and shoppers, and wants markets on the plaza
//! * the college trains staff for the shops, and wants room for classes
//!
//! The clock starts on opening day, or on the day of the promise if that is later. Trust belongs to
//! a city, so every project there shares it ([`super::Holding`]). A project that never promises
//! anything goes exactly as it would without partners.

use serde::{Deserialize, Serialize};

use super::plan::Partners;
use super::venture::{Account, Refusal, Stage, Venture};
use super::{dollars, usd};
use crate::world::Money;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Who {
    Office,
    Center,
    Lender,
    Street,
    College,
}

pub const PARTNERS: usize = 5;
/// Trust in a player nobody knows yet, out of 100.
pub const NEUTRAL: f64 = 50.0;

impl Who {
    pub const ALL: [Who; PARTNERS] = [Who::Office, Who::Center, Who::Lender, Who::Street, Who::College];

    /// What this partner is called where the project is.
    pub fn name(self, p: &Partners) -> &str {
        match self {
            Who::Office => &p.office.name,
            Who::Center => &p.center.name,
            Who::Lender => &p.lender.name,
            Who::Street => &p.street.name,
            Who::College => &p.college.name,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Promise {
    pub who: Who,
    /// The day it has to be kept by. Not known until the shops are open.
    pub due: Option<u32>,
    /// How many jobs, leases, markets or classrooms, and how many there are so far.
    pub need: u32,
    pub done: u32,
    /// Reminders given.
    warned: u32,
}

/// The project's side of its dealings with the partners.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Circle {
    /// How far each partner trusts the player, 0 to 100. The same for every project in a city.
    pub trust: [f64; PARTNERS],
    /// Changes the holding company has not passed on yet.
    pub(super) news: [f64; PARTNERS],
    pub promises: Vec<Promise>,
    /// Whether the last promise to each was kept.
    pub last: [Option<bool>; PARTNERS],
    /// The day from which each would talk about another promise.
    pub again: [u32; PARTNERS],
    /// Grant money that would have to be paid back if the jobs do not come.
    pub grant: Money,
    /// The grant has been asked for. There is one to a project.
    asked: bool,
}

impl Default for Circle {
    fn default() -> Self {
        Circle { trust: [NEUTRAL; PARTNERS], news: [0.0; PARTNERS], promises: Vec::new(), last: [None; PARTNERS], again: [0; PARTNERS], grant: 0, asked: false }
    }
}

impl Venture {
    pub fn promise(&self, who: Who) -> Option<&Promise> {
        self.partners.promises.iter().find(|p| p.who == who)
    }

    /// Does this partner work for the project? They do from the day of a promise until one is broken.
    pub fn helps(&self, who: Who) -> bool {
        let c = &self.partners;
        c.trust[who as usize] >= self.site.partners.least && (self.promise(who).is_some() || c.last[who as usize] == Some(true))
    }

    /// What this partner wants from the plan as it is now, or from a promise already made.
    pub fn wanted(&self, who: Who) -> u32 {
        if let Some(p) = self.promise(who).filter(|p| p.due.is_some()) {
            return p.need;
        }
        let (p, units) = (&self.site.partners, self.bays() as f64);
        match who {
            Who::Office => (p.office.jobs * units).round() as u32,
            Who::Center => (p.center.shops * units).ceil() as u32,
            Who::Lender => (p.lender.shops * units).ceil() as u32,
            Who::Street => p.street.markets,
            Who::College => 1,
        }
    }

    /// Days from opening, or from the promise, to the date it is due.
    pub fn time_for(&self, who: Who) -> u32 {
        let p = &self.site.partners;
        match who {
            Who::Office => p.office.days,
            Who::Center => p.center.days,
            Who::Lender => p.lender.days,
            Who::Street => p.street.days,
            Who::College => p.college.days,
        }
    }

    /// The grant for the jobs in the plan.
    pub fn grant_offer(&self) -> Money {
        usd(self.site.partners.office.grant * self.wanted(Who::Office) as f64)
    }

    pub fn can_promise(&self, who: Who) -> Result<(), Refusal> {
        if self.plan.buildings == 0 || self.stage >= Stage::Sold {
            return Err(Refusal::NotNow);
        }
        if self.promise(who).is_some() || who == Who::Office && self.partners.asked {
            return Err(Refusal::Already);
        }
        if self.trouble.is_some() || self.behind() > 0 {
            return Err(Refusal::Trouble);
        }
        if self.day < self.partners.again[who as usize] {
            return Err(Refusal::NotYet { days: self.partners.again[who as usize] - self.day });
        }
        if self.partners.trust[who as usize] < self.site.partners.least {
            return Err(Refusal::NoTrust);
        }
        if who == Who::Street && !self.plan.local_first {
            return Err(Refusal::ChainsFirst);
        }
        Ok(())
    }

    /// Shake hands: the partner starts to help, and the player has something to do by a date.
    pub fn make_promise(&mut self, who: Who) -> Result<(), Refusal> {
        self.can_promise(who)?;
        self.partners.asked |= who == Who::Office;
        self.partners.promises.push(Promise { who, due: None, need: self.wanted(who), done: 0, warned: 0 });
        let name = who.name(&self.site.partners);
        self.tell(format!("You have made a promise to {name}."));
        if self.stage == Stage::Open {
            self.start_clocks();
        }
        Ok(())
    }

    /// The shops are open: every promise gets its date, and the city pays its grant.
    pub(super) fn start_clocks(&mut self) {
        for k in 0..self.partners.promises.len() {
            let p = self.partners.promises[k];
            if p.due.is_some() {
                continue;
            }
            let (need, due) = (self.wanted(p.who), self.day + self.time_for(p.who));
            if p.who == Who::Office {
                let grant = self.grant_offer();
                self.pay(Account::City, Account::Project, grant);
                self.partners.grant = grant;
                self.taxable += dollars(grant) * self.owned();
            }
            self.partners.promises[k] = Promise { due: Some(due), need, ..p };
        }
    }

    /// One more step towards a promise.
    pub(super) fn count(&mut self, who: Who) {
        if let Some(p) = self.partners.promises.iter_mut().find(|p| p.who == who && p.due.is_some()) {
            p.done += 1;
        }
    }

    /// Jobs in the project's shops today.
    pub(super) fn count_jobs(&mut self, jobs: u32) {
        if let Some(p) = self.partners.promises.iter_mut().find(|p| p.who == Who::Office) {
            p.done = jobs;
        }
    }

    pub(super) fn trust(&mut self, who: Who, by: f64) {
        self.partners.news[who as usize] += by;
    }

    fn is_met(&self, p: &Promise) -> bool {
        let enough = if p.who == Who::Office { self.site.partners.office.enough } else { 1.0 };
        p.done as f64 >= enough * p.need as f64
    }

    /// What the city would want back if it counted the jobs today.
    pub fn grant_at_risk(&self) -> Money {
        match self.promise(Who::Office) {
            Some(p) if !self.certain && !self.is_met(p) => (self.partners.grant as f64 * (1.0 - p.done as f64 / p.need.max(1) as f64)).round() as Money,
            _ => 0,
        }
    }

    /// Promises that would be broken if the player left the project today.
    pub fn unkept(&self) -> impl Iterator<Item = &Promise> {
        self.partners.promises.iter().filter(|p| !self.is_met(p))
    }

    /// See which promises are kept, and which are late. Forecasts take them as kept.
    pub(super) fn check_promises(&mut self) {
        if self.certain || self.partners.promises.is_empty() {
            return;
        }
        if !self.plan.local_first && self.promise(Who::Street).is_some() {
            self.end_promise(Who::Street, false);
        }
        for p in self.partners.promises.clone() {
            let Some(due) = p.due else { continue };
            // Jobs are counted once, on the day. Everything else is kept as soon as it is done.
            if self.day >= due || p.who != Who::Office && self.is_met(&p) {
                self.end_promise(p.who, self.is_met(&p));
                continue;
            }
            let left = due - self.day;
            let warned = self.site.partners.warnings.iter().filter(|&&w| left <= w).count() as u32;
            if warned > p.warned {
                self.partners.promises.iter_mut().filter(|q| q.who == p.who).for_each(|q| q.warned = warned);
                if !self.is_met(&p) {
                    let name = p.who.name(&self.site.partners);
                    self.tell(format!("Your promise to {name} is due in {left} days. You have done {} of {}.", p.done, p.need));
                }
            }
        }
    }

    fn end_promise(&mut self, who: Who, kept: bool) {
        let back = if who == Who::Office && !kept { self.grant_at_risk() } else { 0 };
        self.partners.promises.retain(|p| p.who != who);
        self.partners.last[who as usize] = Some(kept);
        self.partners.again[who as usize] = self.day + self.site.partners.rest;
        if who == Who::Office {
            self.partners.grant = 0;
        }
        let p = &self.site.partners;
        let (name, up, down, others) = (who.name(p), p.kept, p.broken, p.others);
        if kept {
            self.trust(who, up);
            self.tell(format!("You kept your promise to {name}. They trust you more."));
            return;
        }
        for w in Who::ALL {
            self.trust(w, if w == who { -down } else { -others });
        }
        self.tell(format!("You broke your promise to {name}.{} The other partners have heard about it, and so have the people who rent shops.", if back > 0 { format!(" The city wants {} of its grant back.", super::money(back)) } else { String::new() }));
        // A project the bank has taken has nothing left to pay with.
        if back > 0 && self.stage != Stage::Lost {
            self.taxable -= dollars(back) * self.owned();
            self.bill(back, Account::City);
        }
    }

    /// The player is out of the project. What has not been done by now never will be.
    pub(super) fn leave_partners(&mut self) {
        if self.certain {
            return;
        }
        for p in self.partners.promises.clone() {
            // A promise that never got a date asked for nothing yet, but nobody got anything either.
            self.end_promise(p.who, p.due.is_some() && self.is_met(&p));
        }
    }

    /// How bad the player's name is in this city: 0 with ordinary trust, 1 when no partner has any left.
    /// People who might rent a shop ask around first.
    pub fn bad_name(&self) -> f64 {
        let mean = self.partners.trust.iter().sum::<f64>() / PARTNERS as f64;
        (1.0 - mean / NEUTRAL).max(0.0)
    }

    /// Share of the rent that new tenants knock off because of that.
    pub fn rent_lost(&self) -> f64 {
        self.site.partners.cheaper * self.bad_name()
    }

    /// Speed at which shops fill, next to the usual.
    pub fn haste(&self) -> f64 {
        1.0 - self.site.partners.slower * self.bad_name()
    }

    /// What partners who speak up for the project, or against it, add to its local support.
    pub fn voice(&self) -> f64 {
        let p = &self.site.partners;
        Who::ALL.iter().map(|&w| if self.helps(w) { p.word } else { 0.0 } + p.opinion * (self.partners.trust[w as usize] - NEUTRAL)).sum()
    }
}
