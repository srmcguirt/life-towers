//! New owners the small business center brings to a project's empty shops, and the deals the player
//! can offer them. After that they are on their own: they earn, struggle and fail like any other
//! business of the simulation.

use serde::{Deserialize, Serialize};

use super::partners::{NEUTRAL, Who};
use super::venture::{Account, MONTH, Stage};
use super::{Village, dollars, usd};
use crate::config::NS;
use crate::lease::{Applicant, business_name};
use crate::world::{Money, credits};

/// People the center has found for one empty shop. It is kept for them until the player answers.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Introduction {
    /// The shop, by its first unit.
    pub shop: usize,
    /// The last day to answer.
    pub until: u32,
    pub people: Vec<Applicant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deal {
    /// The rent they offer.
    Usual,
    /// Low rent for two years, and the landlord pays for fitting out the shop.
    Starter,
    /// Less rent, and a share of sales above what they expect to sell.
    Share,
}

/// What a business owes beyond its rent.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Side {
    uid: u64,
    name: String,
    since: u32,
    /// Sales a day above which the landlord gets a share, and the day that ends.
    above: Option<(Money, u32)>,
    /// Still owed to the community lender, and paid back a day.
    owed: Money,
    back: Money,
    /// It has not been open for a year.
    new: bool,
}

impl Village {
    /// The same person with that deal, and with a loan from the community lender if they get one.
    pub fn with_deal(&self, a: &Applicant, deal: Deal, loan: bool) -> Applicant {
        let (w, p) = (&self.world, &self.venture.site.partners);
        let (v, s, mut a) = (a.office as usize, a.sector.idx(), a.clone());
        let costs = |rent: Money| w.opening_plan(v, s, credits(rent) as f32).1.max(1.0);
        let mut savings = a.savings_days as f64 * costs(a.terms.rent) as f64;
        let mut more = 0;
        match deal {
            Deal::Usual => {}
            Deal::Starter => {
                a.terms.rent = scaled(a.terms.rent, 1.0 - p.center.rent_cut);
                a.terms.days = p.center.lease;
                a.terms.free_days = 0;
                more += w.setup_costs(v, a.sector).0;
            }
            Deal::Share => a.terms.rent = scaled(a.terms.rent, 1.0 - p.center.share_cut),
        }
        let mut back = 0;
        if loan {
            a.terms.days = p.lender.lease;
            let sum = self.loan();
            more += sum;
            back = self.payment(sum);
        }
        a.own += more;
        savings += credits(more);
        a.savings_days = (savings / costs(a.terms.rent) as f64) as f32;
        a.margin = w.expected_margin(v, s, credits(a.terms.rent + back) as f32);
        a
    }

    /// The community lender's loan, in the simulation's credits.
    fn loan(&self) -> Money {
        self.to_credits(usd(self.venture.site.partners.lender.loan * self.venture.rent_level()))
    }

    /// What it takes to pay that back, a day.
    fn payment(&self, sum: Money) -> Money {
        let l = &self.venture.site.partners.lender;
        // About half the sum is still owed on an ordinary day.
        scaled(sum, (1.0 / l.years + l.rate / 2.0) / 365.0)
    }

    /// The landlord's bill for a starter lease.
    pub fn fitting_out(&self, a: &Applicant) -> Money {
        self.to_dollars(self.world.setup_costs(a.office as usize, a.sector).0)
    }

    /// Rent somebody the shop on these terms. Everybody else who was waiting for it goes home.
    pub fn take_in(&mut self, uid: u64, deal: Deal, loan: bool) -> Result<String, String> {
        let shown = self.owners.as_ref().and_then(|o| o.people.iter().find(|a| a.uid == uid)).ok_or("they are not waiting any more")?;
        if loan && (deal == Deal::Starter || !self.venture.helps(Who::Lender)) {
            return Err("the lender wants a longer lease".into());
        }
        let v = shown.office as usize;
        let a = self.with_deal(shown, deal, loan);
        let bill = if deal == Deal::Starter { self.fitting_out(shown) } else { 0 };
        self.venture.afford(bill).map_err(|e| e.to_string())?;
        let (name, days) = (business_name(uid, a.sector), a.terms.days);
        let level = self.expected_sales(v, a.sector.idx());
        self.world.applicants.push(a);
        if let Err(e) = self.world.accept(uid) {
            self.world.applicants.retain(|a| a.uid != uid);
            return Err(e.to_string());
        }
        self.owners = None;
        self.venture.bill(bill, Account::Builders);
        let day = self.venture.day;
        let sum = if loan { self.loan() } else { 0 };
        self.sides.push(Side {
            uid,
            name: name.clone(),
            since: day,
            above: (deal == Deal::Share).then_some((level, day + days)),
            owed: scaled(sum, 1.0 + self.venture.site.partners.lender.rate * self.venture.site.partners.lender.years / 2.0),
            back: self.payment(sum),
            new: true,
        });
        if deal == Deal::Starter {
            self.venture.count(Who::Center);
        }
        if loan {
            self.venture.count(Who::Lender);
        }
        Ok(name)
    }

    /// Send them home. The shop can be let to others again.
    pub fn turn_down(&mut self) {
        self.owners = None;
    }

    /// Sales a day that a business of this trade counts on in this shop.
    fn expected_sales(&self, v: usize, s: usize) -> Money {
        let w = &self.world;
        let capacity = w.opening_plan(v, s, 0.0).0;
        crate::world::cents((capacity * w.entrant_load(v, s, capacity).min(1.0)) as f64)
    }

    /// Shares of sales come in and loans are paid back, before the day's rent is counted.
    pub(super) fn collect(&mut self) {
        let share = self.venture.site.partners.center.share;
        let day = self.venture.day;
        let w = &mut self.world;
        for s in &mut self.sides {
            let Some(i) = w.firm_by_uid(s.uid) else { continue };
            let have = |w: &crate::TowerWorld| w.pop.cash_reserve[i].max(0);
            if let Some((level, until)) = s.above {
                if day >= until || !w.is_mine(w.pop.suite_idx[i] as usize) {
                    s.above = None;
                } else {
                    let part = scaled((w.pop.last_revenue[i] - level).max(0), share).min(have(w));
                    w.pop.cash_reserve[i] -= part;
                    w.ledger.player += part;
                }
            }
            let back = s.back.min(s.owed).min(have(w));
            w.pop.cash_reserve[i] -= back;
            w.ledger.external_out += back;
            s.owed -= back;
        }
    }

    /// A day with the partners: how the new owners are doing, and who comes next.
    pub(super) fn partners_day(&mut self) {
        let day = self.venture.day;
        if self.venture.stage != Stage::Open {
            (self.owners, self.classes) = (None, None);
            self.sides.clear();
            return;
        }
        let p = &self.venture.site.partners;
        for mut s in std::mem::take(&mut self.sides) {
            if self.world.firm_by_uid(s.uid).is_none() {
                if s.new {
                    self.venture.trust(Who::Center, -p.closed);
                    self.venture.tell(format!("{} did not make it through its first year.", s.name));
                }
                continue;
            }
            if s.new && day >= s.since + 365 {
                s.new = false;
                self.venture.trust(Who::Center, p.lasted);
                self.venture.tell(format!("{} has made it through its first year.", s.name));
            }
            if s.new || s.owed > 0 || s.above.is_some() {
                self.sides.push(s);
            }
        }
        self.classes = self.classes.filter(|c| day < c.1);
        if let Some(o) = &self.owners {
            if day > o.until || !self.world.lettable(o.shop) {
                self.owners = None;
            } else {
                // The letting agent leaves this shop alone meanwhile.
                let shop = o.shop as u32;
                self.world.applicants.retain(|a| a.office != shop);
            }
        } else if day % MONTH == 0 && self.moving_in.is_none() && self.venture.helps(Who::Center) && self.venture.dice(9) < p.center.introductions {
            self.introduce();
        }
    }

    /// Find people whose trade is missing around one of the empty shops.
    fn introduce(&mut self) {
        let empty: Vec<usize> = self.shops().into_iter().filter(|&v| self.world.lettable(v)).collect();
        if empty.is_empty() {
            return;
        }
        let p = &self.venture.site.partners.center;
        let trust = self.venture.partners.trust[Who::Center as usize];
        let shop = empty[(self.venture.dice(10) * empty.len() as f64) as usize];
        self.world.applicants.retain(|a| a.office as usize != shop);
        let mut people: Vec<(f64, Applicant)> = (0..NS).filter_map(|s| Some((self.venture.dice(20 + s as u64), self.world.sound_out(shop, true, Some(s))?))).collect();
        people.sort_by(|a, b| a.0.total_cmp(&b.0));
        people.truncate(if trust >= p.trusted { 3 } else { 2 });
        if people.is_empty() {
            return;
        }
        let people: Vec<Applicant> = people.into_iter().map(|(luck, mut a)| {
            a.uid = self.world.next_uid;
            self.world.next_uid += 1;
            // Advice helps a little, and more so for a landlord they trust. Savings differ by person.
            let costs = self.world.opening_plan(shop, a.sector.idx(), credits(a.terms.rent) as f32).1;
            let days = p.savings * (trust / NEUTRAL) * (0.5 + luck);
            a.own += crate::world::cents(days * costs as f64);
            a.savings_days += days as f32;
            a
        }).collect();
        let n = people.len();
        self.owners = Some(Introduction { shop, until: self.venture.day + p.wait, people });
        let name = &self.venture.site.partners.center.name;
        self.venture.tell(if n == 1 { format!("Somebody wants to open a shop here. They come from {name}.") } else { format!("{n} people want to open a shop here, and you can pick one. They come from {name}.") });
    }

    /// Lend the college an empty shop for its classes. It pays no rent.
    pub fn hold_classes(&mut self) -> Result<(), String> {
        if self.venture.stage != Stage::Open || self.venture.promise(Who::College).is_none() || self.classes.is_some() {
            return Err("nobody is asking for that now".into());
        }
        let kept = self.owners.as_ref().map(|o| o.shop);
        let w = &self.world;
        let shop = self.shops().into_iter().filter(|&v| w.lettable(v) && Some(v) != kept).min_by_key(|&v| (w.bays_of(v), v)).ok_or("every shop is let")?;
        let days = self.venture.site.partners.college.lends;
        self.world.close_shop(shop, days as u16);
        self.classes = Some((shop, self.venture.day + days));
        self.venture.count(Who::College);
        Ok(())
    }

    /// Dollars in the simulation's credits.
    fn to_credits(&self, m: Money) -> Money {
        let one = dollars(self.to_dollars(crate::world::cents(1.0)));
        crate::world::cents(dollars(m) / one)
    }

    /// People waiting for the player's answer. A letting agent answers those who came by themselves, and a manager everybody.
    pub fn waiting(&self) -> usize {
        if self.venture.manager.is_some() {
            return 0;
        }
        self.owners.as_ref().map_or(0, |o| o.people.len()) + if self.world.letting_agent { 0 } else { self.world.applicants.len() }
    }

    pub(super) fn jobs(&self) -> u32 {
        let w = &self.world;
        (0..w.pop.len()).filter(|&i| w.is_mine(w.pop.suite_idx[i] as usize)).map(|i| w.pop.headcount[i] as u32).sum()
    }

    /// Where the college teaches, if it does.
    pub fn classroom(&self) -> Option<usize> {
        self.classes.map(|c| c.0)
    }
}

fn scaled(m: Money, by: f64) -> Money {
    (m as f64 * by).round() as Money
}
