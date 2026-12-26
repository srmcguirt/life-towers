//! What the player has built before, and what investors ask of them for it.
//!
//! Somebody new has to bring a large part of the owners' money. Places that opened and paid off their
//! loans, and local partners who trust the player, bring that down, so the same cash builds more. That
//! is how a small lot leads to a big project: nothing is locked, but the player has to have their part.
//!
//! Buildings for other companies ([`super::jobs`]) count a little too.
//!
//! Finished places count wherever the next one is. Trust stays in the city where it was earned.

use super::plan::{Plan, Site};
use super::venture::{Account, Refusal, Stage, Venture};
use super::{Holding, Village, usd};
use crate::world::Money;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    /// Places that opened, and those that paid off their first building loan with nobody hurt.
    pub opened: u32,
    pub paid: u32,
    /// Places the bank took.
    pub lost: u32,
    /// Local partners who trust the player where the next project is.
    pub partners: u32,
    /// Buildings finished for other companies.
    pub jobs: u32,
    pub points: i32,
}

impl Holding {
    /// What investors know about the player when a project is planned here.
    pub fn record(&self, here: &Village, site: &Site) -> Record {
        let all = self.projects(here);
        let count = |f: fn(&Venture) -> bool| all.iter().filter(|v| f(&v.venture)).count() as u32;
        let mut r = Record {
            opened: count(|v| v.opened.is_some() && v.stage != Stage::Lost),
            paid: count(Venture::proven),
            lost: count(|v| v.stage == Stage::Lost),
            jobs: self.jobs.finished(),
            ..Record::default()
        };
        let p = &site.record;
        if let Some(v) = all.iter().find(|v| v.venture.site.city == site.city) {
            r.partners = v.venture.partners.trust.iter().filter(|&&t| t >= p.trusted).count() as u32;
        }
        r.points = [(r.opened, p.opened), (r.paid, p.paid), (r.lost, p.lost), (r.partners, p.partner)].iter().map(|&(n, each)| n as i32 * each).sum();
        // It was somebody else's money, so it takes a few of them to count.
        let t = &self.jobs.rules.trust;
        r.points += (r.jobs / t.points).min(t.most) as i32;
        r
    }

    /// The least part of the owners' money that investors ask the player to bring to a project here.
    pub fn asks(&self, here: &Village, site: &Site) -> f64 {
        site.player.asks(self.record(here, site).points)
    }

    /// About what the player has to bring for a plot, on top of the bank's and the investors' money.
    /// Everything before the loan is theirs alone.
    pub fn your_part(&self, here: &Village, site: &Site) -> Money {
        let p = &site.pursuit;
        let early = usd(p.bid + p.diligence + p.rezoning);
        let owners = Plan::first(site).budget(site).to_fund() as f64 * (1.0 - site.loan.to_cost) + early as f64;
        early.max((self.asks(here, site) * owners) as Money)
    }

    /// Could the player pay their part of a project here?
    pub fn can_start(&self, here: &Village, site: &Site) -> Result<(), Refusal> {
        let (need, have) = (self.your_part(here, site), here.venture.balance(Account::Holding));
        if have < need { Err(Refusal::Unproven { need, have }) } else { Ok(()) }
    }

    /// Investors look at the record again until the loan is signed.
    pub(super) fn investors_look(&mut self, here: &mut Village) {
        let planned: Vec<(u32, f64)> = self.projects(here).iter().filter(|v| v.venture.stage <= Stage::Ready).map(|v| (v.number, self.asks(here, v.venture.site))).collect();
        for (number, asked) in planned {
            if let Some(v) = self.away.iter_mut().chain([&mut *here]).find(|v| v.number == number) {
                v.venture.asked = asked;
            }
        }
    }
}
