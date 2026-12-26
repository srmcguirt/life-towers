//! Buildings that the player puts up for other companies.
//!
//! A company in one of the cities needs a building and asks the player to get it built. The company
//! pays for all of it, and the player gets a fee in stages. Extra costs and lateness come out of that
//! fee. With the job goes one of three contracts for the years after:
//!
//! * [`Contract::Manage`]: look after the building for a yearly fee
//! * [`Contract::Share`]: take a smaller fee now, for a share of the profit later
//! * [`Contract::Land`]: buy the land, let it to the company, and get the building in the end
//!
//! A job is not a project of the player's own: it has no loan, no investors and no shops to fill, so it
//! is far simpler than a [`super::Venture`]. It shares with those the player's cash, time, tax return
//! and record, and the city it stands in. The player never runs the company in the building.
//!
//! What is on offer follows from the seed, the city and the month alone. So it makes no difference
//! when the player looks, and a game without jobs plays as if there were none.
//!
//! All figures are in `config/jobs.toml`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::holding::Word;
use super::lots::{self, FEET, Spot};
use super::map::inside;
use super::plan::{Plan, Site};
use super::venture::{Account, INFLATION, MONTH, Refusal};
use super::{Holding, Village, dollars, money, usd};
use crate::city::{self, City, LotUse, Project};
use crate::config::MacroCfg;
use crate::history::History;
use crate::lease::business_name;
use crate::rng::philox2;
use crate::world::{Money, Sector};

macro_rules! table {
    ($name:ident { $($field:ident: $t:ty),* $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $(pub $field: $t),* }
    };
}

table!(Offers { chance: f64, slump: f64, stays: u32, ages: [f64; 2] });
table!(Trust { sizes: Vec<[f64; 2]>, points: u32, most: u32 });
table!(Working {
    fee: Vec<[f64; 2]>, young: f64, start: f64, finish: f64, staff: f64, helper: f64, design: u32, spare_days: u32,
    dearer: f64, dearer_by: f64, later: f64, later_by: f64, alone: f64, late: f64, hurry: f64, hurry_days: u32, hurry_most: f64, patience: u32,
});
table!(Clients { closing: Vec<[f64; 2]>, slump: f64, leaving: f64, empty: f64, signing: f64, rises: f64 });
table!(Manage { rent: f64, least: f64, staff: f64, time: f64, years: u32, dropped: f64, careless: f64, sold: f64 });
table!(Share { fee: f64, first: f64, share: f64, loan: f64, running: f64, worth: f64, sells: [u32; 2], waits: u32, selling: f64, early: f64 });
table!(Lease { rent: f64, rises: f64, every: u32, years: u32, again: u32, stays: f64, cheaper: f64, taken_on: f64, half_done: f64, old: f64, empty: f64 });
table!(Figures { sizes: [f64; 2], cost: f64, rent: f64, cap: f64, risk: f64, stalls: f64, trips: f64, often: f64 });
table!(Kinds { store: Figures, restaurant: Figures, clinic: Figures, office: Figures, depot: Figures });
table!(Rules { offers: Offers, trust: Trust, work: Working, clients: Clients, manage: Manage, share: Share, land: Lease, kinds: Kinds });

impl Rules {
    pub fn usual() -> &'static Rules {
        static RULES: OnceLock<Rules> = OnceLock::new();
        RULES.get_or_init(|| toml::from_str(include_str!("../../config/jobs.toml")).expect("config/jobs.toml is valid"))
    }

    fn of(&self, kind: Kind) -> &Figures {
        match kind {
            Kind::Store => &self.kinds.store,
            Kind::Restaurant => &self.kinds.restaurant,
            Kind::Clinic => &self.kinds.clinic,
            Kind::Office => &self.kinds.office,
            Kind::Depot => &self.kinds.depot,
        }
    }
}

/// The last step whose first number has been reached.
fn step(steps: &[[f64; 2]], at: f64) -> f64 {
    steps.iter().rev().find(|s| at >= s[0]).or(steps.first()).map_or(0.0, |s| s[1])
}

/// What a company wants to have built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Store,
    Restaurant,
    Clinic,
    Office,
    Depot,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Store, Kind::Restaurant, Kind::Clinic, Kind::Office, Kind::Depot];

    /// "a clinic"
    pub fn name(self) -> &'static str {
        match self {
            Kind::Store => "a store",
            Kind::Restaurant => "a restaurant",
            Kind::Clinic => "a clinic",
            Kind::Office => "an office",
            Kind::Depot => "a freight depot",
        }
    }

    /// Whose buildings these are, among the game's trades.
    fn trades(self) -> &'static [Sector] {
        match self {
            Kind::Store => &[Sector::RetailLobby],
            Kind::Restaurant => &[Sector::AmenityCafe],
            Kind::Clinic => &[Sector::HealthClinic],
            Kind::Office => &[Sector::TechStartup, Sector::FinanceLaw, Sector::Consulting, Sector::PropertyInsurance],
            Kind::Depot => &[Sector::Logistics],
        }
    }
}

/// What the player gets out of the building once it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Contract {
    /// Look after it for a yearly fee.
    Manage,
    /// A smaller fee now, and a share of the profit later.
    Share,
    /// Buy the land and let it to the company.
    Land,
}

impl Contract {
    pub const ALL: [Contract; 3] = [Contract::Manage, Contract::Share, Contract::Land];

    pub fn name(self) -> &'static str {
        match self {
            Contract::Manage => "Look after it",
            Contract::Share => "Share the profit",
            Contract::Land => "Keep the land",
        }
    }
}

/// A company that wants a building. Its money is in dollars of the month in which it came up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    /// The city by the name of its file, and the month in which the company came up. Together they tell offers apart.
    pub city: String,
    pub month: u32,
    /// The first month in which it is gone.
    pub until: u32,
    pub client: String,
    /// Years it has been in business.
    pub age: u32,
    pub kind: Kind,
    /// Kilometres from the middle of the city, and in words.
    pub at: [f64; 2],
    pub address: String,
    /// The empty lot it goes on, if it is one from the city's list.
    pub lot: Option<String>,
    /// Square feet.
    pub size: f64,
    /// Everything but the land and the player's fee, and what of that is for surprises.
    pub cost: Money,
    pub spare: Money,
    pub land: Money,
    /// What the building is worth in rent a year, and what a buyer wants to earn on its price.
    pub rent: Money,
    pub cap: f64,
    /// The usual fee for getting it built.
    pub fee: Money,
    /// Days from signing to opening, if all goes well.
    pub days: u32,
    /// Interest on what its owners borrow.
    pub rate: f64,
    /// Years after opening at which its owners want to sell it.
    pub sells: u32,
}

/// What a contract comes to if all goes well, at today's prices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terms {
    /// For getting it built, and what the player's people cost meanwhile.
    pub fee: Money,
    pub staff: Money,
    /// What the player has to bring on signing.
    pub cash: Money,
    /// What the contract pays in its first year, and what people cost out of that.
    pub yearly: Money,
    pub yearly_staff: Money,
    /// Years that it runs to begin with, or until the owners sell.
    pub years: u32,
    /// The player's share of a sale after those years, with rents as they usually rise.
    pub at_sale: Money,
}

fn part(m: Money, share: f64) -> Money {
    (m as f64 * share).round() as Money
}

/// Years in months of thirty days.
fn years(days: u32) -> u32 {
    days / (12 * MONTH)
}

impl Offer {
    /// What a buyer would pay for the finished building with its land on an ordinary day.
    pub fn worth(&self) -> Money {
        part(self.rent, 1.0 / self.cap)
    }

    pub fn whole(&self) -> Money {
        self.cost + self.land
    }

    /// Would there be a profit to share? Many companies build for their own use, whatever it is worth to others.
    pub fn shares(&self, r: &Rules) -> bool {
        self.worth() as f64 >= r.share.worth * self.whole() as f64
    }

    /// Does the company offer this contract?
    pub fn has(&self, r: &Rules, c: Contract) -> bool {
        c != Contract::Share || self.shares(r)
    }

    pub fn terms(&self, r: &Rules, c: Contract) -> Terms {
        let staff = part(self.fee, r.work.staff);
        let plain = Terms { fee: self.fee, staff, cash: 0, yearly: 0, yearly_staff: 0, years: 0, at_sale: 0 };
        match c {
            Contract::Manage => {
                let yearly = part(self.rent, r.manage.rent).max(12 * self.least(r));
                Terms { yearly, yearly_staff: part(yearly, r.manage.staff), years: r.manage.years, ..plain }
            }
            Contract::Land => Terms { cash: self.land, yearly: part(self.land, r.land.rent), years: r.land.years, ..plain },
            Contract::Share => {
                let fee = part(self.fee, r.share.fee);
                let mut o = Owners::begin(r, self.whole() + fee);
                let year = |k: u32| (1.0 + r.clients.rises).powi(k as i32);
                let mut yearly = 0;
                for k in 0..self.sells {
                    let got: Money = (0..12).map(|_| o.month(r, part(self.rent, year(k)), self.rate)).sum();
                    if k == 0 {
                        yearly = got;
                    }
                }
                let at_sale = o.sale(r, part(self.worth(), year(self.sells)));
                Terms { fee, yearly, years: self.sells, at_sale, ..plain }
            }
        }
    }

    /// The least a manager gets a month, at the prices of when the company came up.
    fn least(&self, r: &Rules) -> Money {
        usd(r.manage.least * (1.0 + INFLATION).powf((self.month * city::DAYS) as f64 / 365.0))
    }
}

/// The money of those who own a building that the player shares the profit of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Owners {
    own: Money,
    loan: Money,
    /// What they should have earned by now on their own money, and have not.
    short: Money,
}

impl Owners {
    fn begin(r: &Rules, cost: Money) -> Owners {
        let loan = part(cost, r.share.loan);
        Owners { own: cost - loan, loan, short: 0 }
    }

    /// A month's rent comes in. Returns the player's share of what is left over.
    fn month(&mut self, r: &Rules, rent: Money, rate: f64) -> Money {
        let left = part(rent, (1.0 - r.share.running) / 12.0) - part(self.loan, rate / 12.0);
        self.short += part(self.own, r.share.first / 12.0) - left;
        let over = (-self.short).max(0);
        self.short += over;
        part(over, r.share.share)
    }

    /// The player's share of what is left when the building is sold at this price.
    fn sale(&self, r: &Rules, price: Money) -> Money {
        let left = part(price, 1.0 - r.share.selling) - self.loan - self.own - self.short;
        part(left.max(0), r.share.share)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// Drawings, permits and building.
    Building,
    /// The building is open and the contract pays.
    Open,
    /// Nobody is in the building, or nobody pays for the land.
    Empty,
    Over,
}

/// Whose money moves between the player and everybody else. The company pays its builders by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Party {
    /// The companies, and those who buy a building or the land from the player.
    Clients,
    /// The player's people.
    Staff,
    Builders,
    Sellers,
    Taxes,
    /// The player's bank account, which is in the books of the project on screen.
    Bank,
}

/// One building for somebody else.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Job {
    /// From 0 in the order they were signed.
    pub number: u32,
    pub offer: Offer,
    pub contract: Contract,
    pub step: Step,
    /// Who is in the building now, and how many years they have been in business.
    pub client: String,
    pub age: u32,
    /// Days of the game: when it was signed, by when it has to be ready, and when it was handed over.
    pub signed: u32,
    pub promised: u32,
    pub opened: Option<u32>,
    /// When the contract for the years after began to run.
    pub began: Option<u32>,
    /// Days of work done, and what it takes by now.
    pub done: u32,
    pub days: u32,
    /// What the builders have asked for on top.
    pub extra: Money,
    /// The fee so far.
    pub paid: Money,
    /// Somebody else runs it, and it takes none of the player's time. They are paid for a month at a time.
    pub helper: bool,
    /// For how many days they have.
    helped: u32,
    /// Days won back with overtime.
    pub hurried: u32,
    /// Bills for it that the player could not pay, and since when.
    pub behind: Money,
    pub since: Option<u32>,
    /// The day when somebody next decides about the contract.
    pub next: u32,
    /// Times it has gone on, or that a sale was put off.
    pub again: u32,
    /// What the place pays in rent a year now: for the building, or for the land.
    pub rent: Money,
    owners: Owners,
    /// How much of the attention it needs it has had of late, from 0 to 1.
    pub cared: f64,
    /// The building is the player's, not only the land.
    pub yours: bool,
    /// Its place in the city, once it stands.
    pub spot: Option<usize>,
    /// Everything that it has brought the player, less what it cost them, before tax.
    pub made: Money,
    /// The last thing that happened, and when.
    pub said: (u32, String),
}

/// The player's jobs for other companies and the money that went through their hands for them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Jobs {
    /// As they were when the game began, so that newer figures do not change a contract.
    #[serde(deserialize_with = "super::saved::rules")]
    pub rules: &'static Rules,
    pub all: Vec<Job>,
    purse: Purse,
}

impl Default for Jobs {
    fn default() -> Jobs {
        Jobs { rules: Rules::usual(), all: Vec::new(), purse: Purse::default() }
    }
}

/// What the day is like for every job.
#[derive(Clone, Copy)]
struct Day {
    today: u32,
    seed: u64,
    /// 0 is normal, -1 as bad as at the bottom after 2008.
    swing: f64,
    /// How much a building's price follows that, and what an empty one costs a year for each square foot.
    values: f64,
    idle: f64,
    /// What a forced sale brings next to an ordinary one.
    auction: f64,
    /// Price level next to the first day, and tax on what a sale brings.
    level: f64,
    gains: f64,
    /// How much of the attention it needs a job gets from the player.
    care: f64,
}

/// The money of the player's jobs, next to what is in their bank account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Purse {
    books: BTreeMap<Party, Money>,
    /// Profit of this year, for the tax return, and tax not paid yet.
    taxable: f64,
    tax_due: Money,
    /// The player's cash while a job is being dealt with.
    #[serde(skip)]
    cash: Money,
}

impl Purse {
    fn get(&mut self, from: Party, amount: Money) {
        *self.books.entry(from).or_default() -= amount;
        *self.books.entry(Party::Bank).or_default() += amount;
        self.cash += amount;
    }

    /// Pay a bill as far as the money goes. Returns what is left to pay.
    fn pay(&mut self, to: Party, amount: Money) -> Money {
        let now = amount.min(self.cash.max(0)).max(0);
        self.get(to, -now);
        amount - now
    }

    /// The year is over, and tax on its profit is due. A loss waits for the next year.
    fn settle(&mut self, rate: f64) {
        self.tax_due += usd(self.taxable.max(0.0) * rate);
        self.taxable = self.taxable.min(0.0);
    }
}

/// A number from 0 to 1 that only depends on the game, the job, the day and what it is for.
fn dice(seed: u64, day: u32, job: u32, what: u64) -> f64 {
    (philox2(seed, day as u64, (job as u64) << 8 | what, 0x70b5).0 >> 11) as f64 / (1u64 << 53) as f64
}

/// Something that is usually small and now and then large, with this average.
fn skewed(dice: f64, average: f64) -> f64 {
    -average * (1.0 - dice).max(0.01).ln()
}

/// How a job turns out in a hundred tries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct JobOdds {
    /// What the player usually ends up with after tax, and in the worst and the best ten.
    pub typical: Money,
    pub bad: Money,
    pub good: Money,
    /// Times that it costs the player more than it brings, that the building is late, and that the company closes down
    /// before it is finished.
    pub lost: u32,
    pub late: u32,
    pub closed: u32,
    /// Years until it is all over, usually.
    pub years: f64,
}

/// Longest that a contract is followed when a job is tried out. Whatever is left is sold then.
const LONG: u32 = 15;

impl Job {
    fn new(r: &Rules, number: u32, offer: &Offer, contract: Contract, today: u32) -> Job {
        Job {
            number, contract, step: Step::Building, client: offer.client.clone(), age: offer.age, signed: today, promised: today + offer.days + r.work.spare_days, opened: None, began: None,
            done: 0, days: offer.days, extra: 0, paid: 0, helper: false, helped: 0, hurried: 0, behind: 0, since: None, next: u32::MAX, again: 0, rent: 0, owners: Owners::default(),
            cared: 1.0, yours: false, spot: None, made: 0, said: (today, format!("You build it for {}.", offer.client)), offer: offer.clone(),
        }
    }

    /// The land is bought and the first part of the fee comes in.
    fn begin(&mut self, r: &Rules, purse: &mut Purse, t: Terms) {
        // Land is not a cost for the tax return. It is taken off the price when it is sold.
        purse.pay(Party::Sellers, t.cash);
        self.made -= t.cash;
        let first = part(t.fee, r.work.start);
        self.earn(purse, first);
        self.paid = first;
    }

    /// "Harbor Dental, a clinic"
    pub fn name(&self) -> String {
        format!("{}, {}", self.offer.client, self.offer.kind.name())
    }

    /// Is there anything still to come?
    pub fn runs(&self) -> bool {
        self.step != Step::Over
    }

    /// How much of the player's time it takes, next to a place of their own.
    pub fn time(&self, r: &Rules) -> f64 {
        match (self.step, self.contract) {
            (Step::Building, _) if !self.helper => 1.0,
            (Step::Open, Contract::Manage) => r.manage.time,
            _ => 0.0,
        }
    }

    pub fn progress(&self) -> f64 {
        self.done as f64 / self.days.max(1) as f64
    }

    /// The day it will be ready as things stand.
    pub fn ready(&self, today: u32) -> u32 {
        today + self.days.saturating_sub(self.done)
    }

    /// The fee that was agreed on.
    pub fn fee(&self, r: &Rules) -> Money {
        self.offer.terms(r, self.contract).fee
    }

    /// What the player's people cost each month until it is ready.
    fn staff(&self, r: &Rules) -> Money {
        part(self.offer.fee, r.work.staff * MONTH as f64 / self.offer.days as f64)
    }

    /// What somebody costs a month who runs it in the player's place.
    pub fn helper_costs(&self, r: &Rules) -> Money {
        part(self.offer.fee, r.work.helper * MONTH as f64 / self.offer.days as f64)
    }

    /// What comes off the fee if it is ready on this day: for costs beyond what was set aside, and for lateness.
    pub fn lost(&self, r: &Rules, ready: u32) -> (Money, Money) {
        let fee = self.fee(r);
        let over = (self.extra - self.offer.spare).clamp(0, fee);
        let late = part(self.offer.cost, r.work.late * ready.saturating_sub(self.promised) as f64);
        (over, late.min(fee - over))
    }

    /// The price of overtime, and the days it wins back. None if there is nothing to win.
    pub fn overtime(&self, r: &Rules) -> Option<(Money, u32)> {
        let w = &r.work;
        let days = w.hurry_days;
        let open = self.step == Step::Building && self.hurried + days <= (w.hurry_most * self.offer.days as f64) as u32 && self.days - self.done > 2 * days;
        open.then(|| (part(self.offer.cost, w.late * w.hurry * days as f64), days))
    }

    /// What it brings the player in a year as things stand, after what people cost.
    pub fn yearly(&self, r: &Rules) -> Money {
        if self.step != Step::Open {
            return 0;
        }
        match self.contract {
            Contract::Manage => 12 * part(self.managing(r), 1.0 - r.manage.staff),
            Contract::Share => {
                let mut o = self.owners;
                (0..12).map(|_| o.month(r, self.rent, self.offer.rate)).sum()
            }
            Contract::Land => self.rent,
        }
    }

    /// The fee for looking after it for a month.
    fn managing(&self, r: &Rules) -> Money {
        part(self.rent, r.manage.rent / 12.0).max(self.offer.least(r))
    }

    /// Say what happened, and keep it for the list of jobs.
    fn tell(&mut self, today: u32, text: String) -> Option<String> {
        self.said = (today, text.clone());
        Some(format!("{}: {text}", self.offer.client))
    }

    fn earn(&mut self, purse: &mut Purse, amount: Money) {
        purse.get(Party::Clients, amount);
        purse.taxable += dollars(amount);
        self.made += amount;
    }

    fn spend(&mut self, purse: &mut Purse, to: Party, amount: Money) {
        purse.taxable -= dollars(amount);
        self.made -= amount;
        self.behind += purse.pay(to, amount);
    }

    /// Somebody pays the player for good. Tax is due on what it brings beyond what it cost.
    fn cash_in(&mut self, purse: &mut Purse, day: &Day, price: Money, cost: Money) {
        purse.get(Party::Clients, price);
        self.made += price;
        purse.tax_due += part((price - cost).max(0), day.gains);
        self.step = Step::Over;
    }

    /// The chance in one month that whoever is in the building closes down.
    fn closes(&self, r: &Rules, day: &Day) -> f64 {
        let c = &r.clients;
        step(&c.closing, self.age as f64) * r.of(self.offer.kind).risk * (1.0 + c.slump * (-day.swing).max(0.0)) / 12.0
    }

    /// Rent for the whole building with its land today, if it was let anew.
    fn market(&self, day: &Day, r: &Rules) -> Money {
        let since = (day.today.saturating_sub(self.offer.month * city::DAYS)) as f64 / 365.0;
        let old = if self.yours { r.land.old } else { 1.0 };
        part(self.offer.rent, old * (1.0 + INFLATION).powf(since))
    }

    /// What the player could sell their part of it for today, and what it cost them. None if there is nothing to sell.
    fn price(&self, r: &Rules, day: &Day) -> Option<(Money, Money)> {
        let feel = (day.values * day.swing).exp();
        let sold = |m: f64| (m * feel * (1.0 - r.share.selling)) as Money;
        match (self.contract, self.step) {
            (Contract::Share, Step::Open | Step::Empty) => {
                let full = if self.step == Step::Open { 1.0 } else { r.land.empty };
                Some((part(self.owners.sale(r, (self.rent as f64 / self.offer.cap * feel * full) as Money), r.share.early), 0))
            }
            (Contract::Land, Step::Open | Step::Empty) => {
                let open = self.step == Step::Open;
                let worth = match (self.yours, open) {
                    (true, true) => self.rent as f64 / self.offer.cap,
                    (true, false) => self.market(day, r) as f64 / self.offer.cap * r.land.empty,
                    (false, true) => {
                        let land = self.rent as f64 / (self.offer.cap - r.land.cheaper);
                        // Near the end a buyer also pays for the building that they are about to get.
                        let left = self.next.saturating_sub(day.today) as f64 / (12 * MONTH) as f64;
                        let soon = r.land.old * self.market(day, r) as f64 / self.offer.cap * (1.0 + self.offer.cap).powf(-left);
                        if self.last_lease(r) { land.max(soon) } else { land }
                    }
                    (false, false) => self.offer.land as f64 * day.level / self.level() * r.land.half_done,
                };
                Some((sold(worth), self.offer.land))
            }
            _ => None,
        }
    }

    /// What happens on the day `next`.
    pub fn coming(&self, r: &Rules) -> &'static str {
        match self.contract {
            Contract::Manage => "They decide again",
            Contract::Share => "They plan to sell",
            Contract::Land if self.yours => "The rent is set again",
            Contract::Land if self.last_lease(r) => "The building will be yours",
            Contract::Land if years(self.next - self.began.unwrap_or(self.next)) >= r.land.years => "They decide if they stay",
            Contract::Land => "The rent goes up",
        }
    }

    /// Does the building go to the player when this lease of the land ends?
    fn last_lease(&self, r: &Rules) -> bool {
        self.began.is_some_and(|b| self.again >= r.land.again && years(self.next.saturating_sub(b)) >= r.land.years)
    }

    /// Price level when the company came up.
    fn level(&self) -> f64 {
        (1.0 + INFLATION).powf((self.offer.month * city::DAYS) as f64 / 365.0)
    }

    /// One day passes. Returns what the player should hear.
    fn day(&mut self, r: &Rules, day: &Day, purse: &mut Purse, city: Option<&mut City>) -> Option<String> {
        if self.behind > 0 {
            self.behind = purse.pay(Party::Staff, self.behind);
        }
        self.since = if self.behind > 0 { self.since.or(Some(day.today)) } else { None };
        let number = self.number;
        let roll = |what: u64| dice(day.seed, day.today, number, what);
        let month = (day.today - self.signed) % MONTH == 0;
        if month && (day.today - self.signed) % (12 * MONTH) == 0 {
            self.age += 1;
        }
        self.cared += (if self.helper { 1.0 } else { day.care } - self.cared) / 180.0;
        if self.step == Step::Open && self.contract == Contract::Share && self.began.is_some_and(|b| day.today > b && (day.today - b) % (12 * MONTH) == 0) {
            self.rent = part(self.rent, 1.0 + r.clients.rises);
        }
        match self.step {
            Step::Over => None,
            Step::Building => {
                if self.since.is_some_and(|d| day.today >= d + r.work.patience) {
                    self.step = Step::Over;
                    if self.contract != Contract::Land {
                        return self.tell(day.today, "You could not pay your people for three months, so somebody else finishes the building.".into());
                    }
                    self.step = Step::Empty;
                    return self.tell(day.today, "You could not pay your people for three months, so the work has stopped. The land is still yours.".into());
                }
                self.done += 1;
                if self.helper {
                    self.helped += 1;
                    if self.helped % MONTH == 0 && self.done < self.days {
                        let price = self.helper_costs(r);
                        self.spend(purse, Party::Staff, price);
                    }
                }
                let mut said = None;
                if month {
                    if roll(1) < self.closes(r, day) {
                        return self.gives_up(r, day);
                    }
                    let staff = self.staff(r);
                    self.spend(purse, Party::Staff, staff);
                    let often = if self.helper { 1.0 } else { 1.0 + (r.work.alone - 1.0) * (1.0 - day.care) };
                    if roll(2) < r.work.dearer * often {
                        self.extra += part(self.offer.cost, skewed(roll(3), r.work.dearer_by));
                    }
                    if roll(4) < r.work.later * often {
                        let more = skewed(roll(5), r.work.later_by).round() as u32 + 1;
                        let fine = self.ready(day.today) <= self.promised;
                        self.days += more;
                        let ready = self.ready(day.today);
                        if fine && ready > self.promised {
                            said = self.tell(day.today, format!("The work has lost {more} days and will be {} days too late. Overtime can win some back.", ready - self.promised));
                        } else {
                            self.tell(day.today, format!("The work has lost {more} days."));
                        }
                    }
                    let due = part(self.fee(r), r.work.start + (1.0 - r.work.start - r.work.finish) * self.progress()) - self.paid;
                    if due > 0 {
                        self.earn(purse, due);
                        self.paid += due;
                    }
                }
                if self.done >= self.days { self.hand_over(r, day, purse, city) } else { said }
            }
            Step::Open => {
                if month {
                    if let Some(why) = self.someone_leaves(r, day) {
                        return self.without(r, day, purse, city, why);
                    }
                    self.income(r, purse);
                }
                if day.today >= self.next { self.decide(r, day, purse, city) } else { None }
            }
            Step::Empty => {
                if !month {
                    return None;
                }
                if self.yours {
                    let idle = usd(day.idle * day.level * self.offer.size / 12.0);
                    self.spend(purse, Party::Staff, idle);
                } else if self.contract == Contract::Share {
                    self.owners.month(r, 0, self.offer.rate);
                }
                if roll(6) >= (r.clients.signing * day.swing.min(0.0)).exp() / r.clients.empty {
                    return None;
                }
                self.moves_in(r, day, city)
            }
        }
    }

    /// The company closes down while its building goes up.
    fn gives_up(&mut self, r: &Rules, day: &Day) -> Option<String> {
        let lost = self.fee(r) - self.paid;
        if self.contract == Contract::Land {
            self.step = Step::Empty;
            return self.tell(day.today, format!("The company has closed down and the building stands half finished. The last {} of your fee is lost. The land is yours, and somebody may take the building over.", money(lost)));
        }
        self.step = Step::Over;
        self.tell(day.today, format!("The company has closed down and the work has stopped. The last {} of your fee is lost.", money(lost)))
    }

    fn hand_over(&mut self, r: &Rules, day: &Day, purse: &mut Purse, city: Option<&mut City>) -> Option<String> {
        let (over, late) = self.lost(r, day.today);
        let rest = self.fee(r) - self.paid - over - late;
        self.paid += rest;
        if rest >= 0 {
            self.earn(purse, rest);
        } else {
            self.spend(purse, Party::Clients, -rest);
        }
        (self.opened, self.began, self.step, self.helper) = (Some(day.today), Some(day.today), Step::Open, false);
        let year = 12 * MONTH;
        (self.rent, self.next) = match self.contract {
            Contract::Manage => (self.offer.rent, day.today + year),
            Contract::Share => (self.offer.rent, day.today + self.offer.sells * year),
            Contract::Land => (part(self.offer.land, r.land.rent), day.today + r.land.every * year),
        };
        // The owners pay for what surprises really cost. What came off the fee for them is in what they paid the player.
        self.owners = Owners::begin(r, self.offer.whole() - self.offer.spare + self.extra + self.paid);
        self.fill(r, city, true);
        let mut text = match day.today.saturating_sub(self.promised) {
            0 => "The building is finished in time.".to_owned(),
            1 => "The building is finished, a day late.".to_owned(),
            n => format!("The building is finished, {n} days late."),
        };
        if over + late > 0 {
            let why = match (over > 0, late > 0) {
                (true, true) => "extra costs and lateness",
                (true, false) => "extra costs",
                _ => "lateness",
            };
            text += &format!(" You lost {} of your fee to {why}.", money(over + late));
        }
        text += match self.contract {
            Contract::Manage => " From now on you look after it.",
            Contract::Share => " From now on you share its profit.",
            Contract::Land => " From now on the company pays you rent for the land.",
        };
        self.tell(day.today, text)
    }

    /// Tell the city how many customers the building draws.
    fn fill(&mut self, r: &Rules, city: Option<&mut City>, full: bool) {
        // There is none when a job is only tried out.
        let Some(city) = city else { return };
        let spot = *self.spot.get_or_insert_with(|| city.place(self.offer.at));
        city.update(spot, Project { households: 0.0, shops: if full { self.offer.size * r.of(self.offer.kind).trips } else { 0.0 } });
    }

    /// What the contract pays this month.
    fn income(&mut self, r: &Rules, purse: &mut Purse) {
        match self.contract {
            Contract::Manage => {
                let fee = self.managing(r);
                self.earn(purse, fee);
                self.spend(purse, Party::Staff, part(fee, r.manage.staff));
            }
            Contract::Share => {
                let share = self.owners.month(r, self.rent, self.offer.rate);
                self.earn(purse, share);
            }
            Contract::Land => self.earn(purse, self.rent / 12),
        }
    }

    /// Now and then whoever is in the building closes down, or moves out. Whoever holds the lease of the land has to pay
    /// for it, in the building or not.
    fn someone_leaves(&self, r: &Rules, day: &Day) -> Option<bool> {
        let roll = |what: u64| dice(day.seed, day.today, self.number, what);
        let bound = self.contract == Contract::Land && !self.yours;
        if roll(1) < self.closes(r, day) { Some(true) } else { (!bound && roll(7) < r.clients.leaving / 12.0).then_some(false) }
    }

    /// What becomes of the contract when the building has lost its company.
    fn without(&mut self, r: &Rules, day: &Day, purse: &mut Purse, city: Option<&mut City>, closes: bool) -> Option<String> {
        let number = self.number;
        let roll = |what: u64| dice(day.seed, day.today, number, what);
        let why = if closes { "The company has closed down." } else { "The company has moved out." };
        match self.contract {
            Contract::Manage => {
                self.new_client(day);
                if roll(8) < r.manage.sold {
                    self.rent = self.market(day, r);
                    return self.tell(day.today, format!("{why} {} takes over the building, and you still look after it.", self.client));
                }
                self.step = Step::Over;
                self.tell(day.today, format!("{why} {} takes over the building and has somebody of its own to look after it.", self.client))
            }
            // Once others rent the building, its owners stay when one of them closes down.
            Contract::Share if closes && self.client == self.offer.client => {
                self.fill(r, city, false);
                let price = part(self.rent, day.auction / self.offer.cap * (day.values * day.swing).exp());
                let share = self.owners.sale(r, price);
                self.cash_in(purse, day, share, 0);
                let left = if share > 0 { format!("Your share is {}.", money(share)) } else { "Nothing was left for you.".to_owned() };
                self.tell(day.today, format!("{why} The bank has sold the building. {left}"))
            }
            Contract::Share => {
                self.fill(r, city, false);
                self.step = Step::Empty;
                self.tell(day.today, format!("{why} There is no profit to share until somebody new comes."))
            }
            Contract::Land => {
                self.fill(r, city, false);
                self.step = Step::Empty;
                if self.yours {
                    return self.tell(day.today, format!("{why} Your building is empty until somebody new comes."));
                }
                if roll(8) < r.land.taken_on {
                    return self.tell(day.today, format!("{why} The bank is looking for somebody to take over the building, and nobody pays for your land meanwhile."));
                }
                self.yours = true;
                self.tell(day.today, format!("{why} Nobody wants to take over its lease, so the building is yours now. It is empty."))
            }
        }
    }

    /// Somebody new, who has not been in business for as long.
    fn new_client(&mut self, day: &Day) {
        let trades = self.offer.kind.trades();
        let id = philox2(day.seed, day.today as u64, self.number as u64, 0x70b6).0;
        self.client = business_name(id, trades[(id % trades.len() as u64) as usize]);
        self.age = 1 + (20.0 * dice(day.seed, day.today, self.number, 9)) as u32;
    }

    fn moves_in(&mut self, r: &Rules, day: &Day, city: Option<&mut City>) -> Option<String> {
        self.new_client(day);
        self.step = Step::Open;
        self.fill(r, city, true);
        let year = 12 * MONTH;
        if self.yours {
            (self.rent, self.next) = (self.market(day, r), day.today + r.land.every * year);
            return self.tell(day.today, format!("{} has moved in and pays you {} a year.", self.client, money(self.rent)));
        }
        if self.contract == Contract::Share {
            self.rent = self.market(day, r);
            return self.tell(day.today, format!("{} has moved in, so there is a profit to share again.", self.client));
        }
        if self.began.is_none() {
            // The player never finished it, so no rent had come in yet.
            self.began = Some(day.today);
            (self.rent, self.next) = (part(self.offer.land, r.land.rent), day.today + r.land.every * year);
        }
        self.tell(day.today, format!("{} has taken over the building and pays you {} a year for the land.", self.client, money(self.rent)))
    }

    /// The day has come on which somebody decides whether the contract goes on.
    fn decide(&mut self, r: &Rules, day: &Day, purse: &mut Purse, city: Option<&mut City>) -> Option<String> {
        let number = self.number;
        let roll = |what: u64| dice(day.seed, day.today, number, what);
        let year = 12 * MONTH;
        let after = years(day.today - self.began.unwrap_or(day.today));
        match self.contract {
            Contract::Manage => {
                self.next += year;
                let m = &r.manage;
                self.rent = part(self.rent, 1.0 + r.clients.rises);
                let tired = m.careless * (1.0 - self.cared);
                if roll(10) < tired + if after >= m.years { m.dropped } else { 0.0 } {
                    self.step = Step::Over;
                    let why = if tired > m.dropped { "You had no time for the building, so somebody else looks after it now." } else { "Somebody else looks after the building from now on." };
                    return self.tell(day.today, why.into());
                }
                None
            }
            Contract::Share => {
                if day.swing < -0.4 && self.again < r.share.waits {
                    self.again += 1;
                    self.next += year;
                    return self.tell(day.today, "The owners wanted to sell the building now. Prices are low, so they wait another year.".into());
                }
                let price = part(self.rent, (day.values * day.swing).exp() / self.offer.cap);
                let share = self.owners.sale(r, price);
                self.cash_in(purse, day, share, 0);
                let left = if share > 0 { format!("Your share is {}.", money(share)) } else { "There was no profit to share.".to_owned() };
                self.tell(day.today, format!("The owners have sold the building for {}. {left}", money(price)))
            }
            Contract::Land => {
                let l = &r.land;
                self.next += l.every * year;
                if self.yours {
                    self.rent = self.market(day, r);
                    return self.tell(day.today, format!("The company stays and pays you {} a year from now on.", money(self.rent)));
                }
                if after < l.years {
                    self.rent = part(self.rent, 1.0 + l.rises);
                    return self.tell(day.today, format!("The rent for your land rises to {} a year.", money(self.rent)));
                }
                if self.again < l.again && roll(10) < l.stays {
                    self.again += 1;
                    self.rent = part(self.rent, 1.0 + l.rises);
                    return self.tell(day.today, format!("The company stays for another {} years and pays {} a year for your land.", l.every, money(self.rent)));
                }
                self.yours = true;
                if self.again >= l.again {
                    self.rent = self.market(day, r);
                    return self.tell(day.today, format!("The lease of the land is over, so the building is yours. The company stays and pays you {} a year for all of it.", money(self.rent)));
                }
                self.step = Step::Empty;
                self.fill(r, city, false);
                self.tell(day.today, "The company does not want your land any longer. The building is yours now, and it is empty.".into())
            }
        }
    }
}

impl Jobs {
    /// Is there anything still to come from any of them?
    pub fn running(&self) -> impl Iterator<Item = &Job> {
        self.all.iter().filter(|j| j.runs())
    }

    /// Buildings that were finished for others.
    pub fn finished(&self) -> u32 {
        self.all.iter().filter(|j| j.opened.is_some()).count() as u32
    }

    /// How much of the player's time they take, next to places of their own.
    pub fn time(&self) -> f64 {
        self.all.iter().map(|j| j.time(self.rules)).sum()
    }

    /// What they have brought the player so far, before tax.
    pub fn made(&self) -> Money {
        self.all.iter().map(|j| j.made).sum()
    }

    /// Money only moves from one to another, so this is always zero.
    pub(super) fn imbalance(&self) -> Money {
        self.purse.books.values().sum()
    }

    /// This year's profit so far, for the tax return.
    pub(super) fn taxable(&mut self) -> &mut f64 {
        &mut self.purse.taxable
    }

    /// Tax on them that is still to be paid.
    pub fn tax_due(&self) -> Money {
        self.purse.tax_due
    }

    /// What has gone into the player's bank account from here, less what has come out of it.
    pub(super) fn wired(&self) -> Money {
        self.purse.books.get(&Party::Bank).copied().unwrap_or(0)
    }
}

/// The mood of the economy month by month in other histories than the one being played.
fn other_moods(cfg: &MacroCfg) -> &'static [Vec<f64>] {
    static MOODS: OnceLock<Vec<Vec<f64>>> = OnceLock::new();
    MOODS.get_or_init(|| {
        let of = |seed: u64| {
            let h = History::new(cfg, seed);
            (0..60 * 12).map(|m| h.cycle(cfg, m * city::DAYS as u64).mood as f64).collect()
        };
        (0..20).into_par_iter().map(|k| of(0x0dd5 + k)).collect()
    })
}

/// A number for a name that is the same in every game.
fn number_of(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// "in the north of town"
fn part_of_town(at: [f64; 2], most: f64) -> &'static str {
    let [east, north] = at;
    if east.hypot(north) < 0.2 * most {
        "near the middle of town"
    } else if north.abs() > east.abs() {
        if north > 0.0 { "in the north of town" } else { "in the south of town" }
    } else if east > 0.0 {
        "in the east of town"
    } else {
        "in the west of town"
    }
}

impl Holding {
    /// How the economy stood in a month: 0 is normal, -1 as bad as at the bottom after 2008.
    fn swing_in(&self, here: &Village, month: u32) -> f64 {
        let w = &here.world;
        self.swing_of(here, w.history.cycle(&w.cfg.macro_cycle, (month * city::DAYS) as u64).mood as f64)
    }

    fn swing_of(&self, here: &Village, mood: f64) -> f64 {
        (mood / self.first_site(here).swings.bottom).clamp(-1.6, 1.0)
    }

    /// Taxes and slumps are the same everywhere, so those of the first project hold for every job.
    pub(super) fn first_site(&self, here: &Village) -> &'static Site {
        self.away.iter().chain([here]).min_by_key(|v| v.number).expect("there is a project on screen").venture.site
    }

    /// Finished buildings that a company can look at before it trusts the player with its own.
    pub fn finished(&self, here: &Village) -> u32 {
        self.projects(here).iter().filter(|v| v.venture.opened.is_some()).count() as u32 + self.jobs.finished()
    }

    /// The largest building that companies would hand to the player, in square feet.
    pub fn trusted_with(&self, here: &Village) -> f64 {
        step(&self.jobs.rules.trust.sizes, self.finished(here) as f64)
    }

    /// Companies that are looking for somebody to build for them in a city that is open.
    pub fn job_offers(&self, here: &Village, name: &str) -> Vec<Offer> {
        self.job_offers_since(here, name, 1)
    }

    /// Those of them that came up in a month or later.
    pub fn job_offers_since(&self, here: &Village, name: &str, month: u32) -> Vec<Offer> {
        let Some(city) = self.city_named(name) else { return Vec::new() };
        let (now, stays) = ((here.world.tick / city::DAYS as u64) as u32, self.jobs.rules.offers.stays);
        let months: Vec<u32> = ((now + 1).saturating_sub(stays).max(month)..=now).filter(|&m| self.comes_up(here, name, m)).collect();
        if months.is_empty() {
            return Vec::new();
        }
        // The city as it was at the start, so that nothing the player has done since changes an offer.
        let start = City::new(city.data, 0);
        months.into_iter().filter_map(|m| self.offer(here, name, city, &start, m)).filter(|o| self.still_asks(here, o)).collect()
    }

    /// Has a company found nobody else yet, and is its lot still free?
    pub fn still_asks(&self, here: &Village, o: &Offer) -> bool {
        let signed = self.jobs.all.iter().any(|j| j.offer.city == o.city && j.offer.month == o.month);
        let gone = |id: &String| self.city_named(&o.city).is_some_and(|c| c.lots.iter().any(|l| l.id == *id && l.taken.is_some()));
        here.world.tick / (city::DAYS as u64) < o.until as u64 && !signed && !o.lot.as_ref().is_some_and(gone)
    }

    fn chance(&self, name: &str, month: u32, what: u64) -> f64 {
        (philox2(self.seed() ^ number_of(name), month as u64, what, 0x70b7).0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn comes_up(&self, here: &Village, name: &str, month: u32) -> bool {
        let o = &self.jobs.rules.offers;
        self.chance(name, month, 0) < o.chance * (o.slump * self.swing_in(here, month).min(0.0)).exp()
    }

    /// The company that came up in a month.
    fn offer(&self, here: &Village, name: &str, city: &City, start: &City, month: u32) -> Option<Offer> {
        let r = self.jobs.rules;
        let roll = |what: u64| self.chance(name, month, what);
        // Trades that are common in the city build more often.
        let jobs = |k: Kind| k.trades().iter().map(|s| city.data.zones.iter().map(|z| z.jobs[s.idx()]).sum::<f64>()).sum::<f64>() * r.of(k).often;
        let mut left = roll(1) * Kind::ALL.iter().map(|&k| jobs(k)).sum::<f64>();
        let kind = *Kind::ALL.iter().find(|&&k| { left -= jobs(k); left < 0.0 }).unwrap_or(&Kind::Store);
        let f = r.of(kind);
        let [least, most] = f.sizes;
        let wanted = least * (most / least).powf(roll(2));
        let (at, address, lot, size, land) = match self.free_lot(here, name, city, start, month, kind) {
            Some(found) => found,
            None => {
                let at = self.own_ground(city, month, kind)?;
                let far = city.data.zones.iter().filter(|z| z.inside).map(|z| z.at[0].hypot(z.at[1])).fold(1.0, f64::max);
                (at, format!("Its own ground {}", part_of_town(at, far)), None, (wanted / 100.0).round() * 100.0, None)
            }
        };
        let Spot { like, rents, land: ground, works } = lots::spot(name, start, at)?;
        let level = (1.0 + INFLATION).powf((month * city::DAYS) as f64 / 365.0);
        let like = like.at_prices(level);
        let hard = size * (like.shops.cost + like.shops.fit_out) * f.cost + size / 1000.0 * f.stalls * like.site.stall + works * level;
        let (cost, spare) = (hard * (1.0 + like.site.soft + like.site.contingency), hard * like.site.contingency);
        // Land is worth what can be earned on it.
        let land = land.unwrap_or(ground * f.rent * size) * level;
        let [young, old] = r.offers.ages;
        let age = (young + (old - young) * roll(3).powi(2)).floor() as u32;
        let id = philox2(self.seed() ^ number_of(name), month as u64, 4, 0x70b7).0;
        let trades = kind.trades();
        let fee = step(&r.work.fee, cost / level) * if age <= 5 { 1.0 + r.work.young } else { 1.0 };
        let months = Plan::default().build_months(&like, usd(hard));
        let [soon, late] = r.share.sells;
        Some(Offer {
            city: name.to_owned(),
            month,
            until: month + r.offers.stays,
            client: business_name(id, trades[(id % trades.len() as u64) as usize]),
            age,
            kind,
            at,
            address,
            lot,
            size,
            cost: usd(cost),
            spare: usd(spare),
            land: usd((land / 5_000.0).round() * 5_000.0),
            rent: usd(size * like.shops.rent * rents * f.rent),
            cap: like.shops.cap_rate + f.cap,
            fee: usd((cost * fee / 1_000.0).round() * 1_000.0),
            days: r.work.design + (months * MONTH as f64) as u32,
            rate: like.loan.permanent_rate,
            sells: soon + ((late - soon + 1) as f64 * roll(5)) as u32,
        })
    }

    /// An empty lot that a building of this kind goes on: where it is, its address, its name in the list, the square feet it has
    /// room for and its price. Depots go where there are no shops.
    #[allow(clippy::type_complexity)]
    fn free_lot(&self, here: &Village, name: &str, city: &City, start: &City, month: u32, kind: Kind) -> Option<([f64; 2], String, Option<String>, f64, Option<f64>)> {
        if kind == Kind::Depot {
            return None;
        }
        let [least, most] = self.jobs.rules.of(kind).sizes;
        // Nearly all lots with room for a building and its parking are 5 to 18 times its size.
        // A lot that the player has is not free, but the company does not turn to another one. It gives up.
        let mut mine: Vec<&str> = self.jobs.all.iter().filter(|j| j.offer.city == name).filter_map(|j| j.offer.lot.as_deref()).collect();
        mine.extend(self.projects(here).into_iter().filter(|v| v.venture.site.city == name).filter_map(|v| v.venture.site.lot.as_ref()).map(|l| l.id.as_str()));
        let about = 5.0 * least / FEET..=18.0 * most / FEET;
        let mut free: Vec<(u64, &city::Lot)> = city.lots.iter()
            .filter(|l| l.used_for == LotUse::Shops && (l.taken.is_none_or(|t| t > month) || mine.contains(&l.id.as_str())) && about.contains(&(1e4 * l.hectares)))
            .map(|l| (philox2(self.seed() ^ number_of(name), month as u64, l.key, 0x70b8).0, l)).collect();
        free.sort_by_key(|f| (f.0, f.1.key));
        // Working out what fits takes a while.
        free.into_iter().take(12).find_map(|(_, l)| {
            let site = Site::on_lot(name, start, &city::Lot { taken: None, ..l.clone() }).ok()?;
            let room = site.shops.building * site.shops.most as f64;
            let street = site.address.split(',').next().unwrap_or(&site.address).to_owned();
            (least..=most).contains(&room).then(|| (l.at, street, Some(l.id.clone()), room, Some(site.land.price)))
        })
    }

    /// A place where a company of this kind could have ground of its own.
    fn own_ground(&self, city: &City, month: u32, kind: Kind) -> Option<[f64; 2]> {
        let roll = |what: u64| self.chance(&city.data.code, month, what);
        let zones: Vec<_> = city.data.zones.iter().filter(|z| z.inside && z.outline.len() > 3).collect();
        // Customers and staff for most, and room for trucks.
        let wants = |z: &city::Zone| if kind == Kind::Depot { z.all_jobs * z.km2 } else { z.all_jobs + 0.5 * z.people };
        let mut left = roll(20) * zones.iter().map(|z| wants(z)).sum::<f64>();
        let z = zones.iter().find(|z| { left -= wants(z); left < 0.0 }).or(zones.last())?;
        let wide = 0.5 * z.km2.sqrt();
        let near = (0..8).map(|k| [z.at[0] + wide * (roll(21 + 2 * k) - 0.5), z.at[1] + wide * (roll(22 + 2 * k) - 0.5)]);
        Some(near.into_iter().find(|p| inside(p.map(|v| v as f32), &z.outline)).unwrap_or(z.at))
    }

    /// Could the player sign this contract today?
    pub fn can_sign(&self, here: &Village, offer: &Offer, contract: Contract) -> Result<(), Refusal> {
        let r = self.jobs.rules;
        if !offer.has(r, contract) {
            return Err(Refusal::NotNow);
        }
        let finished = self.finished(here);
        if offer.size > self.trusted_with(here) {
            let need = r.trust.sizes.iter().find(|s| s[1] >= offer.size).map_or(finished + 1, |s| s[0] as u32);
            return Err(Refusal::TooBig { need, have: finished });
        }
        let (need, have) = (offer.terms(r, contract).cash, here.venture.balance(Account::Holding));
        if have < need { Err(Refusal::Short { need, have }) } else { Ok(()) }
    }

    /// How a job would turn out in a hundred futures that begin like today: other companies close, other things go wrong,
    /// and the economy takes other turns. The player finishes the building, keeps the contract for up to fifteen years
    /// and then sells what can be sold.
    pub fn job_odds(&self, here: &Village, offer: &Offer, contract: Contract) -> JobOdds {
        let (r, s) = (self.jobs.rules, self.first_site(here));
        let day = self.day_for_jobs(here);
        let (time, busy) = (s.managers.yourself as f64, self.busy(here));
        let moods = other_moods(&here.world.cfg.macro_cycle);
        let now = here.world.cycle.mood as f64;
        let t = offer.terms(r, contract);
        let mut all: Vec<(Money, bool, bool, u32)> = (0..100u64).into_par_iter().map(|k| {
            let u = |what: u64| (philox2(self.seed(), k, what, 0x70b9).0 >> 11) as f64 / (1u64 << 53) as f64;
            // Somewhere in another history where the economy stands about where it does today.
            let mood = &moods[k as usize % moods.len()];
            let from = (u(0) * mood.len() as f64) as usize;
            let far = |m: usize| (mood[(from + m) % mood.len()] - now).abs();
            let from = from + (0..mood.len()).find(|&m| far(m) < 0.004).unwrap_or_else(|| (0..mood.len()).min_by(|&a, &b| far(a).total_cmp(&far(b))).unwrap_or(0));
            let mut purse = Purse { cash: Money::MAX / 4, ..Purse::default() };
            let mut job = Job::new(r, k as u32, offer, contract, day.today);
            job.begin(r, &mut purse, t);
            let mut last = 0;
            for d in 1..=offer.days + (LONG + 2) * 12 * MONTH {
                let mood = mood[(from + (d / city::DAYS) as usize) % mood.len()];
                let day = Day { today: day.today + d, seed: self.seed() ^ 0x5eed, swing: self.swing_of(here, mood), level: day.level * (1.0 + INFLATION).powf(d as f64 / 365.0), care: (time / (busy + job.time(r)).max(1.0)).min(1.0), ..day };
                job.day(r, &day, &mut purse, None);
                last = d;
                if !job.runs() {
                    break;
                }
                if job.began.is_some_and(|b| day.today >= b + LONG * 12 * MONTH) {
                    if let Some((price, cost)) = job.price(r, &day) {
                        job.cash_in(&mut purse, &day, price, cost);
                    }
                    break;
                }
            }
            purse.settle(s.player.tax_rate);
            (job.made - purse.tax_due, job.opened.is_some_and(|o| o > job.promised), job.opened.is_none(), last)
        }).collect();
        let count = |f: fn(&(Money, bool, bool, u32)) -> bool| all.iter().filter(|a| f(a)).count() as u32;
        let (lost, late, closed) = (count(|a| a.0 < 0), count(|a| a.1), count(|a| a.2));
        all.sort_by_key(|a| a.3);
        let years = all[all.len() / 2].3 as f64 / 365.0;
        all.sort_by_key(|a| a.0);
        let at = |k: usize| all[all.len() * k / 10].0;
        JobOdds { typical: at(5), bad: at(1), good: at(9), lost, late, closed, years }
    }

    /// Take a job on. Returns its number.
    pub fn sign(&mut self, here: &mut Village, offer: &Offer, contract: Contract) -> Result<u32, Refusal> {
        if !self.job_offers(here, &offer.city).contains(offer) {
            return Err(Refusal::Gone);
        }
        self.can_sign(here, offer, contract)?;
        if let Some(id) = &offer.lot {
            self.city_mut(&offer.city).claim(id);
        }
        let r = self.jobs.rules;
        let (number, t) = (self.jobs.all.len() as u32, offer.terms(r, contract));
        let mut job = Job::new(r, number, offer, contract, here.world.tick as u32);
        self.with_purse(here, |purse, _| job.begin(r, purse, t));
        self.jobs.all.push(job);
        self.share_time(here);
        Ok(number)
    }

    /// Pay for overtime on a job that runs late.
    pub fn hurry(&mut self, here: &mut Village, number: u32) -> Result<(), Refusal> {
        let r = self.jobs.rules;
        let (price, days) = self.jobs.all.get(number as usize).and_then(|j| j.overtime(r)).ok_or(Refusal::NotNow)?;
        let have = here.venture.balance(Account::Holding);
        if have < price {
            return Err(Refusal::Short { need: price, have });
        }
        let today = here.world.tick as u32;
        self.with_job(here, number, |job, purse, _| {
            job.spend(purse, Party::Builders, price);
            job.days -= days;
            job.hurried += days;
            job.said = (today, format!("Overtime wins back {days} days."));
        });
        Ok(())
    }

    /// Let somebody else run a job, or do it yourself again.
    pub fn hand_to_helper(&mut self, here: &mut Village, number: u32, helper: bool) -> Result<(), Refusal> {
        let job = self.jobs.all.get(number as usize).filter(|j| j.step == Step::Building).ok_or(Refusal::NotNow)?;
        let (price, have) = (if helper && !job.helper { job.helper_costs(self.jobs.rules) } else { 0 }, here.venture.balance(Account::Holding));
        if have < price {
            return Err(Refusal::Short { need: price, have });
        }
        self.with_job(here, number, |job, purse, _| {
            // They want a month's pay when they start.
            job.spend(purse, Party::Staff, price);
            (job.helped, job.helper) = (if job.helper { job.helped } else { 0 }, helper);
        });
        self.share_time(here);
        Ok(())
    }

    /// Stop looking after a building.
    pub fn stop_managing(&mut self, here: &mut Village, number: u32) -> Result<(), Refusal> {
        let today = here.world.tick as u32;
        let job = self.jobs.all.get_mut(number as usize).filter(|j| j.step == Step::Open && j.contract == Contract::Manage).ok_or(Refusal::NotNow)?;
        job.step = Step::Over;
        job.said = (today, "You gave up looking after it.".into());
        self.share_time(here);
        Ok(())
    }

    /// What the player's part of a job would bring today, after costs.
    pub fn job_price(&self, here: &Village, number: u32) -> Option<Money> {
        let job = self.jobs.all.get(number as usize)?;
        job.price(self.jobs.rules, &self.day_for_jobs(here)).map(|p| p.0)
    }

    /// Sell the player's share, their land or their building.
    pub fn sell_job(&mut self, here: &mut Village, number: u32) -> Result<Money, Refusal> {
        let day = self.day_for_jobs(here);
        let (price, cost) = self.jobs.all.get(number as usize).and_then(|j| j.price(self.jobs.rules, &day)).ok_or(Refusal::NotNow)?;
        self.with_job(here, number, |job, purse, day| {
            job.cash_in(purse, day, price, cost);
            job.said = (day.today, format!("You sold your part for {}.", money(price)));
        });
        Ok(price)
    }

    fn with_job(&mut self, here: &mut Village, number: u32, act: impl FnOnce(&mut Job, &mut Purse, &Day)) {
        let day = self.day_for_jobs(here);
        self.with_purse(here, |purse, all| act(&mut all[number as usize], purse, &day));
    }

    /// Do something that moves money between the jobs and the player's bank account.
    fn with_purse(&mut self, here: &mut Village, act: impl FnOnce(&mut Purse, &mut [Job])) {
        let cash = here.venture.balance(Account::Holding);
        let Jobs { purse, all, .. } = &mut self.jobs;
        purse.cash = cash;
        act(purse, all);
        here.venture.wire(purse.cash - cash);
        purse.cash = 0;
    }

    fn day_for_jobs(&self, here: &Village) -> Day {
        let s = self.first_site(here);
        Day {
            today: here.world.tick as u32,
            seed: self.seed(),
            swing: self.swing_of(here, here.world.cycle.mood as f64),
            values: s.swings.values,
            idle: s.site.tax_per_empty_shop,
            auction: s.loan.auction,
            level: Holding::level(here),
            gains: s.player.gains_tax,
            care: self.care(here),
        }
    }

    /// One day passes on every job, after the projects have had theirs. Returns what the player should hear.
    pub(super) fn jobs_day(&mut self, here: &mut Village, year_ends: bool) -> Vec<Word> {
        if self.jobs.all.is_empty() {
            return Vec::new();
        }
        let (day, rate) = (self.day_for_jobs(here), self.first_site(here).player.tax_rate);
        let mut words = Vec::new();
        let (rules, mut cities) = (self.jobs.rules, std::mem::take(&mut self.cities));
        self.with_purse(here, |purse, all| {
            if year_ends {
                purse.settle(rate);
            }
            for job in all.iter_mut().filter(|j| j.runs() || j.behind > 0) {
                let city = cities.iter_mut().find(|c| c.0 == job.offer.city).map(|c| &mut c.1);
                words.extend(job.day(rules, &day, purse, city).map(|text| Word { from: None, text }));
            }
            purse.tax_due = purse.pay(Party::Taxes, purse.tax_due);
        });
        self.cities = cities;
        words
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn begin(seed: u64) -> (Holding, Village) {
        Holding::begin(Site::corner_lot(), seed)
    }

    fn some_offer(h: &Holding, here: &Village) -> Offer {
        let city = &h.cities[0];
        (1..).find_map(|m| h.offer(here, &city.0, &city.1, &City::new(city.1.data, 0), m)).filter(|_| here.number == 0).unwrap()
    }

    /// Finished offices cost 3.8% more than agreed on average and took 6.3% longer, 14% of them a fifth longer or more
    /// (Pankow Foundation and Construction Industry Institute, 2018).
    #[test]
    fn jobs_go_wrong_about_as_often_as_published() {
        let (h, here) = begin(1);
        let (r, offer) = (h.jobs.rules, some_offer(&h, &here));
        let mut all: Vec<(f64, f64)> = (0..4000).map(|k| {
            let mut purse = Purse { cash: Money::MAX / 4, ..Purse::default() };
            let mut job = Job::new(r, k, &offer, Contract::Manage, 0);
            let day = Day { seed: 5, care: 1.0, swing: 0.0, ..h.day_for_jobs(&here) };
            (1..).take_while(|&today| { job.day(r, &Day { today, ..day }, &mut purse, None); job.step == Step::Building }).count();
            (job.extra as f64 / offer.cost as f64, job.days as f64 / offer.days as f64 - 1.0)
        }).collect();
        let mean = |f: fn(&(f64, f64)) -> f64| all.iter().map(f).sum::<f64>() / all.len() as f64;
        let (dearer, longer) = (mean(|a| a.0), mean(|a| a.1));
        assert!((0.025..0.05).contains(&dearer), "{dearer}");
        assert!((0.045..0.08).contains(&longer), "{longer}");
        let much = all.iter().filter(|a| a.1 > 0.2).count() as f64 / all.len() as f64;
        assert!((0.05..0.16).contains(&much), "{much}");
        all.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert!(all[all.len() / 2].1 < 0.04, "most are hardly late");
    }

    #[test]
    fn a_loss_on_jobs_lowers_the_tax_on_projects() {
        let (mut h, mut here) = begin(2);
        let offer = some_offer(&h, &here);
        // Its days are over, so nothing else happens to it.
        h.jobs.all.push(Job { step: Step::Over, ..Job::new(h.jobs.rules, 0, &offer, Contract::Manage, 0) });
        while !here.venture.year_ends() {
            h.step(&mut here);
        }
        (here.venture.taxable, h.jobs.purse.taxable) = (100_000.0, -60_000.0);
        let (cash, rate) = (here.venture.balance(Account::Holding), here.venture.site.player.tax_rate);
        h.step(&mut here);
        assert_eq!(h.jobs.purse.taxable, 0.0);
        let paid = cash - here.venture.balance(Account::Holding) + here.venture.tax_due;
        assert!((dollars(paid) - 40_000.0 * rate).abs() < 5_000.0, "{}", dollars(paid));
        assert_eq!(h.imbalance(&here), 0);
    }

    #[test]
    fn people_who_are_not_paid_stop_working() {
        let (mut h, mut here) = begin(3);
        let offer = some_offer(&h, &here);
        h.jobs.all.push(Job::new(h.jobs.rules, 0, &offer, Contract::Manage, 0));
        let cash = here.venture.balance(Account::Holding);
        // The money is gone the next day.
        here.venture.wire(-cash);
        let mut words = Vec::new();
        for _ in 0..200 {
            words.extend(h.step(&mut here));
            let have = here.venture.balance(Account::Holding);
            here.venture.wire(-have);
        }
        assert_eq!(h.jobs.all[0].step, Step::Over);
        assert!(words.iter().any(|w| w.text.contains("could not pay your people")), "{words:?}");
    }

    /// A job on the day it is finished, with these extra costs. Nobody has closed down on the way.
    fn finished(contract: Contract, extra: f64, helper: bool) -> (Job, Purse, Day, &'static Rules) {
        let (h, here) = begin(4);
        let (r, offer) = (h.jobs.rules, some_offer(&h, &here));
        let (mut job, mut purse, day) = (Job::new(r, 0, &offer, contract, 0), Purse { cash: Money::MAX / 4, ..Purse::default() }, Day { swing: 0.0, ..h.day_for_jobs(&here) });
        job.begin(r, &mut purse, offer.terms(r, contract));
        (job.extra, job.helper) = (offer.spare + part(job.fee(r), extra), helper);
        let day = Day { today: offer.days, ..day };
        job.hand_over(r, &day, &mut purse, None);
        (job, purse, day, r)
    }

    #[test]
    fn a_share_grows_with_the_rent_and_not_with_extra_costs() {
        let (mut job, mut purse, day, r) = finished(Contract::Share, 0.0, false);
        let (rent, plan) = (job.rent, job.offer.terms(r, Contract::Share));
        assert!((job.yearly(r) - plan.yearly).abs() < plan.yearly / 20 + 200, "{} next to {}", job.yearly(r), plan.yearly);
        for today in day.today + 1..=day.today + 24 * MONTH {
            job.age = 50;
            job.day(r, &Day { today, ..day }, &mut purse, None);
        }
        assert!(job.client != job.offer.client || job.rent == part(part(rent, 1.0 + r.clients.rises), 1.0 + r.clients.rises));
        // What the owners save on the fee goes to the builders.
        let dear = finished(Contract::Share, 0.5, false).0;
        assert!(dear.paid < plan.fee);
        assert_eq!(dear.owners, finished(Contract::Share, 0.0, false).0.owners);
    }

    #[test]
    fn help_with_building_ends_with_the_building() {
        let (mut job, mut purse, day, r) = finished(Contract::Manage, 0.0, true);
        assert!(!job.helper && job.time(r) == r.manage.time);
        for today in day.today + 1..=day.today + 11 * MONTH {
            job.day(r, &Day { today, care: 0.5, ..day }, &mut purse, None);
        }
        assert!(job.cared < 0.7);
    }

    /// Near the end of the last lease a buyer pays for the building too, and never less than for the land.
    #[test]
    fn land_is_worth_more_when_the_building_is_about_to_be_yours() {
        let (mut job, _, day, r) = finished(Contract::Land, 0.0, false);
        let began = day.today;
        let price = |job: &Job, today: u32| job.price(r, &Day { today, ..day }).unwrap().0;
        let early = price(&job, began);
        assert_eq!(job.coming(r), "The rent goes up");
        (job.next, job.again) = (began + (r.land.years + r.land.again * r.land.every) * 12 * MONTH, r.land.again);
        assert_eq!(job.coming(r), "The building will be yours");
        assert!(price(&job, job.next - MONTH) > 2 * early && price(&job, job.next - 48 * MONTH) < price(&job, job.next - MONTH));
    }

    #[test]
    fn owners_get_theirs_first() {
        let r = Rules::usual();
        let mut o = Owners { own: 400_000_00, loan: 600_000_00, short: 0 };
        // What they want on their 400,000, and 6% on the loan.
        let first = 400_000.0 * r.share.first + 36_000.0;
        assert_eq!((0..12).map(|_| o.month(r, usd(first / (1.0 - r.share.running)), 0.06)).sum::<Money>(), 0);
        let share: Money = (0..12).map(|_| o.month(r, usd((first + 40_000.0) / (1.0 - r.share.running)), 0.06)).sum();
        assert!((dollars(share) - 40_000.0 * r.share.share).abs() < 10.0, "{share}");
        // A year without rent has to be made up for first.
        (0..12).for_each(|_| assert_eq!(o.month(r, 0, 0.06), 0));
        assert_eq!(o.month(r, usd(200_000.0), 0.06), 0);
        assert_eq!(o.sale(r, usd(1_000_000.0)), 0);
        assert!(o.sale(r, usd(1_500_000.0)) > 0);
    }
}
