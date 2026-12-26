//! People who look after a place for a share of its rent.
//!
//! The player can look after a few open places alone. With more, each gets less of their time: small
//! repairs turn into large ones, and the neighbors see the litter. A manager does the daily work
//! instead. They pick among the new owners that partners bring, hold the markets and find the college a
//! room, as the player promised. Loans, building, prices and selling are always the player's.

use super::partners::Who;
use super::plan::Manager;
use super::venture::{Refusal, Stage, Venture};
use super::{Deal, Holding, Village, dollars, usd};
use crate::world::Money;

impl Venture {
    /// Whoever is paid to look after the place.
    pub fn managed(&self) -> Option<&'static Manager> {
        self.manager.map(|k| &self.site.managers.people[k])
    }

    /// Is there anything to look after? Homes that are for sale look after themselves.
    pub fn has_work(&self) -> bool {
        self.stage == Stage::Open && self.plan.buildings > 0
    }

    /// The share of the rent that goes to whoever looks after the place. The player's own company does it for less.
    pub fn manager_fee(&self) -> f64 {
        self.managed().map_or(self.site.player.management_fee, |m| m.fee)
    }

    /// What the tenants pay a month as things stand, which managers take their share of.
    pub fn rent_a_month(&self) -> Money {
        usd(dollars(self.shops.rent) * 365.0 / 12.0 + self.flats_let * self.flat_rent() * (1.0 - self.site.flats.running))
    }

    /// The share of the rent that is wasted because nobody has enough time for the place.
    pub fn wasted(&self) -> f64 {
        self.site.managers.waste * (1.0 - self.care)
    }

    /// Speed at which shops fill, next to a place with a good name that the player looks after.
    pub fn pace(&self) -> f64 {
        self.haste() * self.managed().map_or(1.0, |m| m.haste)
    }
}

impl Village {
    /// Pay somebody to look after the place from today, or do it yourself again.
    pub fn hire(&mut self, who: Option<usize>) -> Result<(), Refusal> {
        let v = &mut self.venture;
        if !v.has_work() || who.is_some_and(|k| k >= v.site.managers.people.len()) {
            return Err(Refusal::NotNow);
        }
        if v.manager == who {
            return Ok(());
        }
        v.manager = who;
        v.tell(match v.managed() {
            Some(m) => format!("{} looks after {} from today.", m.name, v.site.name),
            None => format!("You look after {} yourself again.", v.site.name),
        });
        // A manager picks the tenants too.
        self.world.letting_agent |= who.is_some();
        Ok(())
    }

    /// Now and then the manager deals with what is waiting.
    pub(super) fn managers_day(&mut self) {
        let v = &self.venture;
        let Some(m) = v.managed().filter(|_| v.has_work()) else { return };
        if v.day % v.site.managers.days != 0 || v.dice(11) >= m.skill {
            return;
        }
        let promised = |w: Who| v.promise(w).is_some_and(|p| p.due.is_some() && p.done < p.need);
        let (teach, market) = (promised(Who::College) && self.classroom().is_none(), promised(Who::Street) && v.day >= v.market);
        if let Some(o) = &self.owners {
            let (deal, loan) = if promised(Who::Center) { (Deal::Starter, false) } else { (Deal::Usual, promised(Who::Lender)) };
            let odds = |a| self.world.prospects(&self.with_deal(a, deal, loan));
            if let Some(best) = o.people.iter().max_by(|a, b| odds(a).total_cmp(&odds(b))).map(|a| a.uid) {
                let _ = self.take_in(best, deal, loan);
            }
        } else if teach && self.hold_classes().is_ok() {
            self.venture.tell("The manager has found the college a room.");
        } else if market {
            let _ = self.venture.hold_market();
        }
    }
}

impl Holding {
    /// Open places with shops that nobody but the player looks after.
    pub fn yours(&self, here: &Village) -> u32 {
        self.projects(here).iter().filter(|v| v.venture.has_work() && v.venture.manager.is_none()).count() as u32
    }

    /// The same with the jobs for other companies, which take the player's time too.
    pub fn busy(&self, here: &Village) -> f64 {
        self.yours(here) as f64 + self.jobs.time()
    }

    /// How much of the attention it needs each place and job gets from the player.
    pub fn care(&self, here: &Village) -> f64 {
        (self.first_site(here).managers.yourself as f64 / self.busy(here).max(1.0)).min(1.0)
    }

    /// The player's time is shared by the places and jobs that nobody else looks after.
    pub(super) fn share_time(&mut self, here: &mut Village) {
        let n = self.busy(here).max(1.0);
        for v in self.away.iter_mut().chain([here]) {
            let v = &mut v.venture;
            v.care = if v.has_work() && v.manager.is_none() { (v.site.managers.yourself as f64 / n).min(1.0) } else { 1.0 };
        }
    }
}
