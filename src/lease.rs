//! Leases: what a tenant and a landlord have agreed, who is asking to move in, and what
//! happens when an agreement runs out.
//!
//! A lease fixes the rent of an office for a number of years. The going rate moves every
//! day; what a sitting tenant pays does not, except for the yearly rise written into the
//! lease. Leaving early costs a fee. The deposit is held apart from everybody's cash and
//! goes back to the tenant, or to the landlord if the tenant goes bust.
//!
//! Other landlords let to whoever is viable, at the going rate. The player's empty offices
//! work differently: founders and growing firms *apply*, each with their own terms, and
//! nobody moves in until the player (or their letting agent) picks one.
//!
//! The player can also hold a single office on somebody else's floor on a *head lease*:
//! pay its landlord a fixed rent, and keep whatever the space can be made to earn.

use serde::{Deserialize, Serialize};

use crate::config::NS;
use crate::evolve::Lineage;
use crate::rng::{self, Stream};
use crate::world::{ActionError, Health, Money, Sector, TowerWorld, Traits, VACANT, cents, credits};

pub const YEAR: u32 = 365;

/// Days here count from the day the business was founded (`BusinessSoA::lease_days`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lease {
    /// For the whole office, per day.
    pub rent: Money,
    pub starts: u32,
    pub ends: u32,
    /// No rent is owed before this day.
    pub free_until: u32,
    /// Yearly increase.
    pub rise: f32,
    pub deposit: Money,
    /// The agreed term is over and the tenant stays on month by month.
    pub rolling: bool,
}

/// What a lease is going to say.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Terms {
    pub rent: Money,
    pub days: u32,
    pub free_days: u32,
    pub rise: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Little money, big plans: offers more rent for a short lease.
    Ambitious,
    Startup,
    /// Well funded and careful: wants a long lease and a rent-free start.
    Cautious,
    /// Has been working out of one of the player's shared workspaces.
    Regular,
    /// A trading business that wants to move here.
    Established,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Ambitious => "Ambitious startup",
            Kind::Startup => "Startup",
            Kind::Cautious => "Well-funded startup",
            Kind::Regular => "Startup from your workspace",
            Kind::Established => "Established business",
        }
    }
}

impl Kind {
    /// Profit they want to see on paper, as a share of their costs, before they commit.
    /// Surprise bills eat about an eighth.
    fn cushion(self) -> f32 {
        match self {
            Kind::Ambitious => 0.08,
            Kind::Startup | Kind::Regular => 0.16,
            Kind::Cautious | Kind::Established => 0.25,
        }
    }
}

impl Kind {
    /// How much of a cushion their plan for the first year allows for.
    fn prudence(self) -> f32 {
        match self {
            Kind::Ambitious => 0.3,
            Kind::Startup | Kind::Regular => 0.8,
            Kind::Cautious | Kind::Established => 1.6,
        }
    }
}

/// Somebody who wants one of the player's offices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Applicant {
    /// The business this is, or will become.
    pub uid: u64,
    /// Anchor of the office applied for.
    pub office: u32,
    pub sector: Sector,
    pub kind: Kind,
    pub terms: Terms,
    /// How many days of fixed costs they could cover, once moved in, with no sales.
    pub savings_days: f32,
    /// Staff on opening day.
    pub staff: u16,
    /// What they expect to make per day once established.
    pub margin: f32,
    pub days_left: u32,
    pub waited: u32,
    pub haggled: bool,
    /// The most rent they would really pay.
    limit: Money,
    pub traits: Traits,
    pub line: Option<Lineage>,
    /// From investors, and the founder's own.
    pub venture: Money,
    pub(crate) own: Money,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answer {
    Pending,
    Agreed,
    Refused,
}

/// A sitting tenant of the player whose lease is running out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Renewal {
    pub uid: u64,
    pub office: u32,
    /// What the tenant proposes.
    pub terms: Terms,
    pub answer: Answer,
    limit: Money,
}

/// An office the player rents from another landlord.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeadLease {
    pub office: u32,
    /// Per day, to the floor's owner.
    pub rent: Money,
    /// Once this is zero the player can hand the office back for nothing.
    pub days_left: u32,
}

fn scaled(m: Money, by: f64) -> Money {
    (m as f64 * by).round() as Money
}

/// A name for a business. The same business always has the same one.
pub fn business_name(uid: u64, sector: Sector) -> String {
    const FIRST: [&str; 24] = [
        "Bright", "North", "Copper", "Maple", "Harbor", "Silver", "Juniper", "Atlas", "Willow", "Summit", "Cobalt", "Lantern", "Orchard", "Granite",
        "Beacon", "Cedar", "Falcon", "Meadow", "Quarry", "Tidal", "Velvet", "Marble", "Ember", "Pioneer",
    ];
    const LAST: [[&str; 6]; NS] = [
        ["Goods", "Outfitters", "Books", "Gifts", "& Co", "Supply"],
        ["Labs", "Software", "Systems", "Digital", "Works", "Cloud"],
        ["Partners", "Capital", "Law", "Advisors", "Trust", "Associates"],
        ["Coffee", "Kitchen", "Bakery", "Cafe", "Deli", "Tea House"],
        ["Freight", "Forwarding", "Shipping", "Dispatch", "Logistics", "Brokerage"],
        ["Dental", "Clinic", "Family Practice", "Physio", "Eye Care", "Health"],
        ["Consulting", "Marketing", "Accounting", "Strategy", "Media", "Advisory"],
        ["Realty", "Insurance", "Properties", "Homes", "Assurance", "Estates"],
    ];
    let (a, b) = rng::philox2(7, 0, uid, 0x4e41);
    format!("{} {}", FIRST[(a % 24) as usize], LAST[sector.idx()][(b % 6) as usize])
}

impl TowerWorld {
    // ---- who is in charge of an office -----------------------------------

    /// May the player let, alter and price this office? They own the floor or hold a head lease.
    #[inline]
    pub fn controls(&self, idx: usize) -> bool {
        self.property.held[idx] || self.is_mine(idx)
    }

    pub fn head_lease(&self, idx: usize) -> Option<&HeadLease> {
        let at = self.anchor_of(idx) as u32;
        self.property.heads.iter().find(|h| h.office == at)
    }

    pub fn firm_by_uid(&self, uid: u64) -> Option<usize> {
        self.pop.uid.iter().position(|&u| u == uid)
    }

    // ---- the agreement ---------------------------------------------------

    /// Terms other landlords let on, at today's asking rent.
    pub fn standard_terms(&self, office: usize, sector: usize) -> Terms {
        let l = &self.cfg.lease;
        Terms {
            rent: cents(self.office_rent(office) as f64),
            days: (l.term_years[sector] * YEAR as f32) as u32,
            free_days: 0,
            rise: l.yearly_rise,
        }
    }

    pub fn deposit(&self, terms: &Terms) -> Money {
        terms.rent * self.cfg.lease.deposit_days as Money
    }

    /// Rent firm `i` runs up today.
    #[inline]
    pub fn rent_today(&self, i: usize) -> Money {
        let l = &self.pop.lease[i];
        if self.pop.lease_days[i] < l.free_until { 0 } else { l.rent }
    }

    /// Days until firm `i` may leave without paying a fee.
    pub fn lease_left(&self, i: usize) -> u32 {
        let l = &self.pop.lease[i];
        if l.rolling { 0 } else { l.ends.saturating_sub(self.pop.lease_days[i]) }
    }

    /// What firm `i` would owe its landlord for walking out today.
    pub fn break_fee(&self, i: usize) -> Money {
        let left = self.lease_left(i);
        if left <= self.cfg.lease.notice_days { 0 } else { self.pop.lease[i].rent * left.min(self.cfg.lease.break_days) as Money }
    }

    /// Put a lease in force. The deposit comes out of the firm's cash.
    pub(crate) fn sign(&mut self, i: usize, terms: Terms) {
        let deposit = self.deposit(&terms).min(self.pop.cash_reserve[i]).max(0);
        self.pop.cash_reserve[i] -= deposit;
        self.ledger.deposits += deposit;
        let now = self.pop.lease_days[i];
        self.pop.lease[i] = Lease {
            rent: terms.rent,
            starts: now,
            ends: now + terms.days.max(1),
            free_until: now + terms.free_days,
            rise: terms.rise,
            deposit,
            rolling: false,
        };
    }

    /// Give the deposit back.
    pub(crate) fn return_deposit(&mut self, i: usize) {
        let deposit = std::mem::take(&mut self.pop.lease[i].deposit);
        self.ledger.deposits -= deposit;
        self.pop.cash_reserve[i] += deposit;
    }

    /// The tenant has defaulted: the deposit is the landlord's.
    pub(crate) fn forfeit_deposit(&mut self, i: usize) {
        let deposit = std::mem::take(&mut self.pop.lease[i].deposit);
        self.ledger.deposits -= deposit;
        let v = self.pop.suite_idx[i] as usize;
        self.pay_owner(v, deposit);
    }

    /// Move a trading business to another office, settling up with the old landlord first.
    /// Returns false, having changed nothing, if it cannot afford to.
    pub(crate) fn move_firm(&mut self, i: usize, target: usize, terms: Terms) -> bool {
        let moving = cents(self.cfg.firm.moving_cost as f64);
        let owed = self.break_fee(i) + self.pop.rent_due[i];
        let have = self.pop.cash_reserve[i] + self.pop.lease[i].deposit;
        if have < moving + owed + self.deposit(&terms) {
            return false;
        }
        self.return_deposit(i);
        let old = self.pop.suite_idx[i] as usize;
        self.pop.cash_reserve[i] -= moving + owed;
        self.ledger.external_out += moving;
        self.pay_owner(old, owed);
        self.pop.rent_due[i] = 0;
        self.vacate(old);
        self.occupy(target, i as u32);
        self.pop.suite_idx[i] = target as u32;
        let uid = self.pop.uid[i];
        self.renewals.retain(|r| r.uid != uid);
        self.sign(i, terms);
        true
    }

    /// Everything about leases that happens once a day, after the books are closed.
    pub(crate) fn lease_day(&mut self, stats: &mut crate::TickStats) {
        let notice = self.cfg.lease.notice_days;
        for i in (0..self.pop.len()).rev() {
            let day = self.pop.lease_days[i];
            let lease = self.pop.lease[i];
            let v = self.pop.suite_idx[i] as usize;
            if day > lease.starts && (day - lease.starts) % YEAR == 0 && !lease.rolling && lease.rise > 0.0 {
                self.pop.lease[i].rent = scaled(lease.rent, 1.0 + lease.rise as f64);
            }
            if !lease.rolling && day + notice == lease.ends && self.controls(v) {
                self.ask_to_renew(i);
                stats.renewals_due += 1;
            }
            if day >= lease.ends {
                self.lease_ends(i, stats);
            }
        }
    }

    /// Vacant offices the player could let today.
    fn players_vacancies(&self) -> Vec<usize> {
        let mut offices: Vec<usize> = self.property.heads.iter().map(|h| h.office as usize).collect();
        for slot in 0..self.floor_built.len() {
            if self.property.floor_owner[slot] == crate::Owner::Player {
                offices.extend(slot * self.suites_per_floor..(slot + 1) * self.suites_per_floor);
            }
        }
        offices.retain(|&v| self.lettable(v));
        offices
    }

    /// A founder is about to take space from another landlord. If one of the player's
    /// offices would suit the business better, they apply for that instead.
    pub(crate) fn shop_around(&mut self, it: &crate::tick::SpawnIntent) -> bool {
        let s = it.sector.idx();
        let best = self
            .players_vacancies()
            .into_iter()
            .filter(|&v| self.in_demand(v, s))
            .map(|v| (self.expected_margin(v, s, self.office_rent(v)), v))
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        let Some(a) = best.filter(|b| b.0 > it.projected_margin).and_then(|(_, v)| self.sound_out(v, false, Some(s))) else {
            return false;
        };
        self.startup_applies(a);
        true
    }

    /// Founders come to look round the player's vacant offices, once a day.
    pub(crate) fn applicants_arrive(&mut self) {
        for v in self.players_vacancies() {
            if let Some(a) = self.sound_out(v, false, None) {
                self.startup_applies(a);
            }
        }
        if let Some(a) = self.graduate().and_then(|v| self.sound_out(v, true, None)) {
            self.startup_applies(a);
        }
    }

    /// The going rate for an office, whatever its owner is asking.
    pub fn going_rent(&self, idx: usize) -> Money {
        cents(self.market_rent(idx) as f64 * self.bays_of(idx) as f64)
    }

    fn can_bear(&self, i: usize) -> Money {
        scaled(self.pop.last_revenue[i], self.pop.rent_tolerance[i] as f64)
    }

    fn ask_to_renew(&mut self, i: usize) {
        let v = self.pop.suite_idx[i] as usize;
        let going = self.going_rent(v);
        let u = rng::unit(self.seed, self.tick, self.pop.uid[i], Stream::Lease) as f64;
        // Moving is a nuisance, so tenants will go a little above the market to stay.
        let limit = self.can_bear(i).min(scaled(going, 1.05 + 0.2 * u));
        let rent = scaled(going, 0.9 + 0.1 * u).min(limit);
        let mut terms = self.standard_terms(v, self.pop.sector[i].idx());
        terms.rent = rent;
        self.renewals.push(Renewal { uid: self.pop.uid[i], office: v as u32, terms, answer: Answer::Pending, limit });
    }

    fn lease_ends(&mut self, i: usize, stats: &mut crate::TickStats) {
        let v = self.pop.suite_idx[i] as usize;
        let uid = self.pop.uid[i];
        let was_rolling = self.pop.lease[i].rolling;
        let request = self.renewals.iter().position(|r| r.uid == uid).map(|k| self.renewals.swap_remove(k));
        match request.map(|r| (r.answer, r.terms)) {
            Some((Answer::Agreed, terms)) => {
                self.return_deposit(i);
                self.sign(i, terms);
                stats.renewed += 1;
                return;
            }
            Some((Answer::Refused, _)) => {
                self.move_out(i);
                stats.moved_away += 1;
                return;
            }
            _ => {}
        }
        let terms = self.standard_terms(v, self.pop.sector[i].idx());
        if !self.controls(v) && terms.rent <= self.can_bear(i).max(self.pop.lease[i].rent) {
            self.return_deposit(i);
            self.sign(i, terms);
            stats.renewed += 1;
        } else {
            // No agreement: stay on by the month, at whatever the going rate is by then.
            let rent = if self.controls(v) && !was_rolling { self.pop.lease[i].rent } else { self.going_rent(v) };
            let lease = &mut self.pop.lease[i];
            lease.rolling = true;
            lease.ends += 30;
            lease.rent = rent;
            if self.controls(v) {
                self.ask_to_renew(i);
            }
        }
    }

    /// A business leaves the city: it pays what it owes and its investors get the rest.
    pub(crate) fn move_out(&mut self, i: usize) {
        let v = self.pop.suite_idx[i] as usize;
        self.return_deposit(i);
        let cash = self.pop.cash_reserve[i];
        let wages = self.pop.payroll_due[i].min(cash);
        let rent = self.pop.rent_due[i].min(cash - wages);
        self.ledger.households += wages;
        self.pay_owner(v, rent);
        self.ledger.vc_pool += cash - wages - rent;
        self.pop.cash_reserve[i] = 0;
        self.remove_business(i);
    }

    // ---- renewals: the player's side --------------------------------------

    fn renewal(&mut self, uid: u64) -> Result<&mut Renewal, ActionError> {
        self.renewals.iter_mut().find(|r| r.uid == uid && r.answer == Answer::Pending).ok_or(ActionError::Gone)
    }

    pub fn accept_renewal(&mut self, uid: u64) -> Result<(), ActionError> {
        self.renewal(uid)?.answer = Answer::Agreed;
        Ok(())
    }

    pub fn refuse_renewal(&mut self, uid: u64) -> Result<(), ActionError> {
        self.renewal(uid)?.answer = Answer::Refused;
        Ok(())
    }

    /// Ask a tenant for more to stay. They agree, or decide to leave when the lease is up.
    pub fn counter_renewal(&mut self, uid: u64, rent: Money) -> Result<bool, ActionError> {
        let r = self.renewal(uid)?;
        let agreed = rent <= r.limit;
        if agreed {
            r.terms.rent = rent.max(0);
        }
        r.answer = if agreed { Answer::Agreed } else { Answer::Refused };
        Ok(agreed)
    }

    // ---- applicants -------------------------------------------------------

    /// Would anyone like this empty office of the player's? Founders drop in at random; one
    /// from a shared workspace (`regular`) or one already looking for space in a given
    /// trade (`only`) comes for certain, and applies if the numbers work.
    pub(crate) fn sound_out(&self, v: usize, regular: bool, only: Option<usize>) -> Option<Applicant> {
        let l = &self.cfg.lease;
        let key = self.suite_key[v] ^ ((regular as u64) << 40 | (only.is_some() as u64) << 41);
        let draw = |k: u64| (rng::philox2(self.seed, self.tick, key, Stream::Lease as u64 + 16 * k).0 >> 40) as f32 / (1u64 << 24) as f32;
        if !regular && only.is_none() && draw(0) >= l.applicant_rate {
            return None;
        }
        let (tower, f, _) = self.coords(v);
        if f > 0 && self.elevator_load[tower * self.floors + f] >= self.cfg.birth.max_elevator_load {
            return None;
        }
        let waiting = self.applicants.iter().filter(|a| a.office as usize == v);
        if waiting.clone().count() >= l.max_applicants as usize {
            return None;
        }
        let bays = self.bays_of(v) as f32;
        let kind = match draw(1) {
            _ if regular => Kind::Regular,
            u if u < 0.35 => Kind::Ambitious,
            u if u < 0.65 => Kind::Startup,
            _ => Kind::Cautious,
        };
        // Rent offered against the going rate, years, rent-free days, and money behind them
        // as a multiple of what their plan for the first year needs.
        let (keen, years, free_days, funds) = match kind {
            Kind::Ambitious => (1.08 + 0.22 * draw(2), 1.0 + (2.0 * draw(3)).floor(), 0, 1.0),
            Kind::Cautious => (0.88 + 0.12 * draw(2), 5.0 + (3.0 * draw(3)).floor(), 60 + 30 * (2.0 * draw(5)) as u32, 1.4 + 0.5 * draw(4)),
            _ => (0.95 + 0.15 * draw(2), 3.0 + (2.0 * draw(3)).floor(), 30 * (2.0 * draw(5)) as u32, 1.1 + 0.2 * draw(4)),
        };
        let going = self.going_rent(v);
        let asked = cents(self.office_rent(v) as f64);
        let willing = scaled(going, keen as f64).min(scaled(asked, 1.1));
        // Which trades could make a living here, against the competition, and what rent does
        // each think it could carry?
        let none = Terms { rent: 0, days: 0, free_days: 0, rise: 0.0 };
        let mut viable = [(0usize, none, 0.0f32, 0 as Money, 0 as Money); NS]; // (trade, terms, margin, most rent, capital)
        let (mut n, mut total) = (0, 0.0);
        for s in 0..NS {
            if only.is_some_and(|o| o != s) || waiting.clone().any(|a| a.sector.idx() == s && a.kind == kind) || !self.in_demand(v, s) {
                continue;
            }
            let before_rent = self.expected_margin(v, s, 0.0);
            let costs = self.opening_plan(v, s, 0.0).1;
            let bearable = |cushion: f32| cents(((before_rent - cushion * costs) / (1.0 + cushion)) as f64);
            let rent = willing.min(bearable(kind.cushion()));
            if (rent as f64) < 0.75 * asked as f64 {
                continue; // cannot make the asking rent work
            }
            let plan = Terms { rent, days: years as u32 * YEAR, free_days, rise: l.yearly_rise };
            let Some(capital) = self.first_year_plan(v, s, &plan, kind.prudence()).filter(|&c| c <= self.backing_limit(v, s, &plan)) else {
                continue; // would not get through the first year
            };
            let margin = before_rent - credits(rent) as f32;
            viable[n] = (s, plan, margin, bearable(0.12), capital);
            n += 1;
            total += 1.0;
        }
        let mut pick = draw(6) * total;
        // They come with a trade in mind, so any that would work here is equally likely.
        let &(s, terms, margin, most, capital) = viable[..n].iter().find(|_| {
            pick -= 1.0;
            pick <= 0.0
        }).or(viable[..n].last())?;
        let sector = Sector::from_idx(s);
        let rent = terms.rent;
        let deposit = self.deposit(&terms);
        // Investors cover the plan. Anything beyond it is the founder's own.
        let venture = capital;
        let own = scaled(capital - deposit, (funds - 1.0) as f64);
        if self.ledger.vc_pool < venture {
            return None;
        }
        let staff = self.cfg.sectors.startup_headcount[s] * bays as u16;
        let (traits, line) = self.founder_traits(v, sector);
        let costs = self.opening_plan(v, s, credits(rent) as f32).1;
        let setup = self.setup_costs(v, sector);
        Some(Applicant {
            uid: 0,
            office: v as u32,
            sector,
            kind,
            terms,
            savings_days: credits(venture + own - deposit - setup.0 - setup.1).max(0.0) as f32 / costs.max(1.0),
            staff,
            margin,
            days_left: l.applicant_days,
            waited: 0,
            haggled: false,
            limit: scaled(rent, 1.0 + 0.2 * draw(7) as f64).min(most),
            traits,
            line,
            venture,
            own,
        })
    }

    /// A trading business has picked out one of the player's offices.
    pub(crate) fn mover_applies(&mut self, i: usize, office: usize) -> bool {
        let uid = self.pop.uid[i];
        let full = self.applicants.iter().filter(|a| a.office as usize == office).count() >= self.cfg.lease.max_applicants as usize;
        if full || self.applicants.iter().any(|a| a.uid == uid) {
            return false;
        }
        let sector = self.pop.sector[i];
        let terms = self.standard_terms(office, sector.idx());
        let u = rng::unit(self.seed, self.tick, uid, Stream::Lease) as f64;
        self.applicants.push(Applicant {
            uid,
            office: office as u32,
            sector,
            kind: Kind::Established,
            terms,
            savings_days: self.pop.runway_days(i),
            staff: self.pop.headcount[i],
            margin: self.pop.profit_avg[i],
            days_left: self.cfg.lease.applicant_days / 2,
            waited: 0,
            haggled: false,
            limit: scaled(terms.rent, 1.0 + 0.2 * u),
            traits: self.pop.traits(i),
            line: Some(self.pop.lineage[i]),
            venture: 0,
            own: 0,
        });
        true
    }

    pub(crate) fn startup_applies(&mut self, mut a: Applicant) {
        a.uid = self.next_uid;
        self.next_uid += 1;
        self.applicants.push(a);
    }

    /// Drop applicants who have waited too long, or whose office or business is gone.
    pub(crate) fn applicant_day(&mut self) {
        let mut list = std::mem::take(&mut self.applicants);
        for a in &mut list {
            a.days_left = a.days_left.saturating_sub(1);
            a.waited += 1;
            // Somebody else may have filled the gap they were counting on.
            if a.kind != Kind::Established {
                a.margin = self.expected_margin(a.office as usize, a.sector.idx(), credits(a.terms.rent) as f32);
            }
        }
        list.retain(|a| {
            let v = a.office as usize;
            a.days_left > 0 && a.margin > 0.0 && self.lettable(v) && self.controls(v) && (a.kind != Kind::Established || self.firm_by_uid(a.uid).is_some())
        });
        self.applicants = list;
        if self.letting_agent {
            self.agent_day();
        }
    }

    /// A sober estimate of the chance that an applicant is still here in a year: the forecast
    /// of its trade's network, which knows how thousands of businesses like it turned out.
    /// One that has traded in the city for years has already come through the hard part.
    pub fn prospects(&self, a: &Applicant) -> f64 {
        if a.kind == Kind::Established {
            return 0.88;
        }
        if let Some(f) = self.applicant_forecast(a) {
            return f.one_year as f64;
        }
        // No trained networks: the average for new businesses.
        0.8
    }

    /// How a prudent landlord ranks an applicant: rent over the lease, weighed by the
    /// chance they are still there to pay it.
    pub fn applicant_score(&self, a: &Applicant) -> f64 {
        let paid = 1.0 - a.terms.free_days as f64 / a.terms.days.max(1) as f64;
        let length = 0.8 + 0.2 * (a.terms.days as f64 / (5 * YEAR) as f64).min(1.0);
        credits(a.terms.rent) * paid * length * (0.3 + 0.7 * self.prospects(a))
    }

    fn agent_day(&mut self) {
        let mut offices: Vec<u32> = self.applicants.iter().map(|a| a.office).collect();
        offices.sort_unstable();
        offices.dedup();
        for office in offices {
            let here = || self.applicants.iter().filter(|a| a.office == office);
            let patient = here().count() < 2 && here().all(|a| a.waited < 14);
            let best = here().max_by(|a, b| self.applicant_score(a).total_cmp(&self.applicant_score(b)).then(b.uid.cmp(&a.uid)));
            let Some((uid, rent)) = best.map(|a| (a.uid, a.terms.rent)).filter(|_| !patient) else {
                continue;
            };
            let fee = rent * self.cfg.lease.agent_fee_days as Money;
            if self.ledger.player >= fee && self.accept(uid).is_ok() {
                self.ledger.player -= fee;
                self.ledger.external_out += fee;
            }
        }
        for k in 0..self.renewals.len() {
            let fair = scaled(self.going_rent(self.renewals[k].office as usize), 0.8);
            if self.renewals[k].answer == Answer::Pending && self.renewals[k].terms.rent >= fair {
                self.renewals[k].answer = Answer::Agreed;
            }
        }
    }

    /// Give an applicant the office. Everybody else who wanted it is turned away.
    pub fn accept(&mut self, uid: u64) -> Result<(), ActionError> {
        let k = self.applicants.iter().position(|a| a.uid == uid).ok_or(ActionError::Gone)?;
        let a = self.applicants[k].clone();
        let v = a.office as usize;
        if !self.controls(v) {
            return Err(ActionError::NotYours);
        }
        if !self.lettable(v) {
            return Err(ActionError::Occupied);
        }
        if a.kind == Kind::Established {
            let i = self.firm_by_uid(uid).ok_or(ActionError::Gone)?;
            if !self.move_firm(i, v, a.terms) {
                self.applicants.swap_remove(k);
                return Err(ActionError::CannotAfford);
            }
        } else {
            if self.ledger.vc_pool < a.venture {
                return Err(ActionError::Insufficient { need: a.venture, have: self.ledger.vc_pool, account: "The applicant's investor" });
            }
            self.ledger.vc_pool -= a.venture;
            self.ledger.external_in += a.own;
            self.spawn(v, a.sector, a.venture + a.own, (a.traits, a.line), a.terms, Some(uid));
        }
        self.applicants.retain(|b| b.office != a.office && b.uid != uid);
        self.refresh_rent();
        Ok(())
    }

    pub fn decline(&mut self, uid: u64) -> Result<(), ActionError> {
        let before = self.applicants.len();
        self.applicants.retain(|a| a.uid != uid);
        if self.applicants.len() < before { Ok(()) } else { Err(ActionError::Gone) }
    }

    /// Ask an applicant for a tenth more. Returns whether they agreed; if not, they walk.
    pub fn haggle(&mut self, uid: u64) -> Result<bool, ActionError> {
        let a = self.applicants.iter_mut().find(|a| a.uid == uid).ok_or(ActionError::Gone)?;
        if a.haggled {
            return Err(ActionError::NothingToDo);
        }
        let more = scaled(a.terms.rent, 1.1);
        if more <= a.limit {
            a.terms.rent = more;
            a.haggled = true;
            Ok(true)
        } else {
            self.decline(uid)?;
            Ok(false)
        }
    }

    // ---- renting an office to sublet ---------------------------------------

    /// Can the player take a head lease on this office, and at what daily rent?
    pub fn head_rent(&self, idx: usize) -> Result<Money, ActionError> {
        if idx >= self.total_suites() {
            return Err(ActionError::OutOfBounds);
        }
        if !self.suite_built[idx] {
            return Err(ActionError::NotBuilt);
        }
        if self.controls(idx) {
            return Err(ActionError::AlreadyYours);
        }
        let at = self.anchor_of(idx);
        if self.grid[at] != VACANT {
            return Err(ActionError::Occupied);
        }
        if self.property.works[at] > 0 {
            return Err(ActionError::UnderWorks);
        }
        Ok(cents(self.office_rent(at) as f64))
    }

    /// Rent a vacant office from its landlord. The first month is paid up front.
    pub fn rent_office(&mut self, idx: usize) -> Result<Money, ActionError> {
        let rent = self.head_rent(idx)?;
        let at = self.anchor_of(idx);
        let first = rent * 30;
        self.need_cash(first)?;
        self.ledger.player -= first;
        self.ledger.landlord += first;
        for v in at..at + self.bays_of(at) {
            self.property.held[v] = true;
        }
        let days_left = (self.cfg.lease.head_term_years * YEAR as f32) as u32;
        self.property.heads.push(HeadLease { office: at as u32, rent, days_left });
        Ok(rent)
    }

    /// What handing a rented office back today would cost.
    pub fn hand_back_fee(&self, idx: usize) -> Money {
        self.head_lease(idx).map_or(0, |h| h.rent * h.days_left.min(self.cfg.lease.head_break_days) as Money)
    }

    /// End a head lease. Any tenant stays, and pays the floor's owner from now on.
    pub fn hand_back(&mut self, idx: usize) -> Result<Money, ActionError> {
        if self.head_lease(idx).is_none() {
            return Err(ActionError::NotYours);
        }
        let fee = self.hand_back_fee(idx);
        self.need_cash(fee)?;
        self.ledger.player -= fee;
        self.ledger.landlord += fee;
        let at = self.anchor_of(idx);
        self.let_go(at..at + self.bays_of(at));
        Ok(fee)
    }

    /// Head rents fall due daily. Returns the total owed today.
    pub(crate) fn head_rents(&mut self) -> Money {
        let mut total = 0;
        for k in 0..self.property.heads.len() {
            let h = self.property.heads[k];
            total += h.rent;
            if h.days_left == 1 {
                // The term is up: the player may stay, at the going rate of the day.
                self.property.heads[k].rent = self.going_rent(h.office as usize);
            }
            self.property.heads[k].days_left = h.days_left.saturating_sub(1);
        }
        total
    }

    /// How much buyers trust the rent of the tenant at `idx`: long leases and healthy
    /// businesses are worth more than a high rent that may stop next month.
    pub(crate) fn dependable_rent(&self, i: usize) -> f64 {
        let v = self.pop.suite_idx[i] as usize;
        let secure = 0.5 + 0.5 * (self.lease_left(i) as f64 / (5 * YEAR) as f64).min(1.0);
        let trust = match self.health(i) {
            Health::Sound => 1.0,
            Health::Slipping => 0.95,
            Health::Struggling => 0.85,
            Health::Failing => 0.65,
        };
        trust * (credits(self.pop.lease[i].rent) * secure + 0.95 * credits(self.going_rent(v)) * (1.0 - secure))
    }
}
