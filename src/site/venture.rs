//! A development from first bid to sale, and everybody's money.
//!
//! The player owns a holding company. It owns a development company, which earns a fee for
//! getting things built; a management company, which earns a fee for looking after them; and a
//! separate company for the project itself, which owns the land and owes the bank. If the
//! project fails, the bank takes that company's property and nothing else.
//!
//! Money goes in long before any comes out: bids, studies and lawyers first, at the player's
//! own risk; then the player's and the investors' capital; then the bank's. Shops open after
//! years, fill slowly, and pay the bank first. Investors get a yearly return on their capital,
//! then the capital itself, and only then does the player's extra share of the profit begin.
//!
//! A downturn can sink it. Shops empty, homes sell slowly and for less, buildings are worth less,
//! and the bank lends less on them, all while interest keeps running. The owners have promised
//! only so much money. After that bills go unpaid, and the player has three months to find a way
//! out before the bank takes the project.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::partners::{Circle, Who};
use super::plan::{Budget, Plan, Site};
use super::{dollars, money, usd};
use crate::history::Date;
use crate::rng::philox2;
use crate::world::Money;

/// Days in one of the project's months.
pub const MONTH: u32 = 30;
/// Days the bank and the builders wait for money they are owed.
pub const PATIENCE: u32 = 90;
/// How fast rents and prices rise, a year.
pub const INFLATION: f64 = 0.025;

/// Everybody whose money moves. What one account loses another gains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Account {
    /// The player's holding company.
    Holding,
    Development,
    Management,
    /// The company that owns this project.
    Project,
    Investors,
    Bank,
    City,
    Builders,
    /// Architects, lawyers, staff, landowners and everyone else who sends a bill.
    Bills,
    /// Shop and flat tenants, and buyers of homes.
    Customers,
    Taxes,
    /// Where the player's first money came from.
    Outside,
}

const ACCOUNTS: usize = Account::Outside as usize + 1;

impl Account {
    const ALL: [Account; ACCOUNTS] = [
        Account::Holding, Account::Development, Account::Management, Account::Project, Account::Investors, Account::Bank,
        Account::City, Account::Builders, Account::Bills, Account::Customers, Account::Taxes, Account::Outside,
    ];
}

/// Accounts are saved by name, so an account that is added later does not mix up old games.
mod by_name {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serializer};

    use super::{ACCOUNTS, Account};
    use crate::world::Money;

    pub fn serialize<S: Serializer>(sums: &[Money; ACCOUNTS], s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(Account::ALL.iter().map(|&a| (a, sums[a as usize])))
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(d: D) -> Result<[Money; ACCOUNTS], D::Error> {
        let mut sums = [0; ACCOUNTS];
        for (a, sum) in BTreeMap::<Account, Money>::deserialize(d)? {
            sums[a as usize] = sum;
        }
        Ok(sums)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Stage {
    /// Drawing up a proposal.
    Planning,
    /// The city is choosing between developers.
    Selection,
    Diligence,
    /// Waiting for the council's vote.
    Rezoning,
    /// Turned down by the council. The same plan has to wait a year; a new one does not.
    Refused,
    Design,
    /// Ready to build, once there is a loan.
    Ready,
    Closing,
    Clearing,
    Building,
    Open,
    Sold,
    /// The bank has taken the project.
    Lost,
}

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::Planning => "Planning",
            Stage::Selection => "City choosing a developer",
            Stage::Diligence => "Checking the site",
            Stage::Rezoning => "Waiting for the council",
            Stage::Refused => "Refused by the council",
            Stage::Design => "Design and permits",
            Stage::Ready => "Ready for a loan",
            Stage::Closing => "Signing the loan",
            Stage::Clearing => "Clearing the site",
            Stage::Building => "Building",
            Stage::Open => "Open",
            Stage::Sold => "Sold",
            Stage::Lost => "Lost to the bank",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Loan {
    pub limit: Money,
    pub owed: Money,
    pub rate: f64,
    /// Day it has to be paid back.
    pub due: u32,
    /// Fixed for ten years with monthly repayments, rather than for the building work.
    pub permanent: bool,
    pub payment: Money,
    pub extended: bool,
    /// Until this day the bank adds interest the project cannot pay to the loan.
    pub grace: u32,
    /// The bank has given that kind of time once, and will not again.
    pub eased: bool,
}

/// The project owes money it does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trouble {
    pub since: u32,
    /// The day the bank takes over.
    pub until: u32,
    /// The whole loan has to be paid back, not just the bills.
    pub loan_due: bool,
}

/// Something being built after opening day. The rest of the village stays open meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Addition {
    /// The whole village once this is finished.
    pub plan: Plan,
    /// What it adds to every line of the budget.
    pub budget: Budget,
    /// Days of permits left, then days of work done out of all of them.
    pub permits: u32,
    pub done: u32,
    pub days: u32,
    spent: Money,
    /// The owners' money for it that has not been spent yet.
    cash: Money,
    /// Share of its shops let before they are built.
    pub prelet: f64,
}

impl Addition {
    pub fn progress(&self) -> f64 {
        self.done as f64 / self.days.max(1) as f64
    }

    pub fn days_left(&self) -> u32 {
        self.permits + self.days - self.done
    }
}

/// What it would take to build something more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quote {
    pub budget: Budget,
    pub cost: Money,
    /// The most the bank lends for it. The owners bring the rest.
    pub loan: Money,
    /// The player's part of what the owners bring, and the investors'.
    pub you: Money,
    pub investors: Money,
    /// Days until it opens, permits included.
    pub days: u32,
    /// Yearly rent when all of it is let, and what all its homes would sell for, after costs.
    pub rent: Money,
    pub sales: Money,
    /// Change in local support once it is finished.
    pub support: f64,
}

/// What somebody has put into the project and is still owed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stake {
    pub paid_in: Money,
    /// Capital not yet returned.
    pub capital: Money,
    /// Preferred return earned and not yet paid.
    pub preferred: Money,
    pub received: Money,
}

/// One month of the project's life, for the charts.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Month {
    pub day: u32,
    /// Everything the player has got out of the project so far, less what they put in.
    pub player: Money,
    pub investors: Money,
    pub loan: Money,
    pub value: Money,
    pub holding: Money,
    pub support: f32,
}

/// What the shops did today.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct ShopDay {
    /// Rent that came in, less what the owner spent on the shops.
    pub net: Money,
    /// Rent the signed leases run up per day.
    pub rent: Money,
    pub let_bays: u32,
    pub bays: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotNow,
    /// The holding company needs this much and has that much.
    Short { need: Money, have: Money },
    /// Investors want to see that the player has their part.
    Unproven { need: Money, have: Money },
    SamePlan { days: u32 },
    /// The bank wants more income before it lends enough to pay off the last loan.
    NotEnoughIncome { short: Money },
    /// The project is worth too little for the bank to wait.
    BankSaysNo { worth: Money, owed: Money },
    Already,
    /// The first building loan has to be gone before a bank lends for more building.
    FirstLoan,
    /// The builders are still here.
    Works,
    NoRoom,
    /// Not while bills are late.
    Trouble,
    /// The last promise to this partner has only just ended.
    NotYet { days: u32 },
    /// A partner remembers a broken promise.
    NoTrust,
    /// A partner only works with places that put local shops first.
    ChainsFirst,
    /// A company only hands a building this large to somebody who has finished so many.
    TooBig { need: u32, have: u32 },
    /// The company has found somebody else.
    Gone,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NotNow => write!(f, "that is not possible at this stage"),
            Refusal::Short { need, have } => write!(f, "your holding company needs {} and has {}", money(*need), money(*have)),
            Refusal::Unproven { need, have } => {
                let near = |m: Money| money((m + 50_000) / 100_000 * 100_000);
                write!(f, "investors want to see your part first, about {}, and you have {}", near(*need), near(*have))
            }
            Refusal::SamePlan { days } => write!(f, "the council will not look at the same plan for another {days} days; change it or wait"),
            Refusal::NotEnoughIncome { short } => write!(f, "a long-term loan would fall {} short of paying off the loan", money(*short)),
            Refusal::BankSaysNo { worth, owed } => write!(f, "the bank will not wait: it is owed {} on a project worth {}", money(*owed), money(*worth)),
            Refusal::Already => write!(f, "that has been done"),
            Refusal::FirstLoan => write!(f, "pay off the building loan or swap it for a long-term one first"),
            Refusal::Works => write!(f, "the builders have to finish first"),
            Refusal::NoRoom => write!(f, "there is no room left"),
            Refusal::Trouble => write!(f, "the late bills come first"),
            Refusal::NotYet { days } => write!(f, "they will talk about another promise in {days} days"),
            Refusal::NoTrust => write!(f, "they do not trust you enough"),
            Refusal::ChainsFirst => write!(f, "they only help places that put local businesses first"),
            Refusal::TooBig { need, have } => write!(f, "for a building this large they want somebody who has finished {need}, and you have finished {have}"),
            Refusal::Gone => write!(f, "they have found somebody else"),
        }
    }
}

type Outcome = Result<(), Refusal>;

/// The player's part in games from before investors looked at a record. It was the same for everybody.
fn a_fifth() -> f64 {
    0.2
}

/// All the attention a place needs.
fn full() -> f64 {
    1.0
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Venture {
    #[serde(deserialize_with = "super::saved::site")]
    pub site: &'static Site,
    pub seed: u64,
    pub day: u32,
    /// Days the game had been going when this project began.
    pub begun: u32,
    pub stage: Stage,
    /// Days until the stage is over, where that is known.
    pub left: u32,
    pub plan: Plan,
    pub budget: Budget,
    #[serde(with = "by_name")]
    accounts: [Money; ACCOUNTS],
    pub you: Stake,
    pub investors: Stake,
    pub loan: Loan,
    /// What is being built after opening day, and the loan for it, which stays until the village
    /// takes a new long-term loan that covers both.
    pub addition: Option<Addition>,
    pub works: Loan,
    pub trees: bool,
    /// Day the weekly market on the plaza ends.
    pub market: u32,
    /// Neighbors' support for the project, 0 to 100.
    pub support: f64,
    /// What the player has done for it, or to it, beyond the plan itself.
    pub goodwill: f64,
    /// Points of support lost to the traffic and full schools the project causes.
    pub nuisance: f64,
    /// Local partners, and what the player has promised them.
    pub partners: Circle,
    pub meetings: u32,
    pub early_plaza: bool,
    /// Share of the shops let before they are built.
    pub prelet: f64,
    refused: Option<(Plan, u32)>,
    /// Building work: days it takes, days done, money spent.
    pub build_days: u32,
    pub build_done: u32,
    spent: Money,
    surprises: Money,
    pub overrun_days: u32,
    pub opened: Option<u32>,
    pub flats_let: f64,
    pub homes_sold: f64,
    /// The month so far.
    shops_net: Money,
    flats_net: Money,
    pub shops: ShopDay,
    /// The player's taxable profit this year, and losses carried forward if negative.
    pub(super) taxable: f64,
    pub tax_due: Money,
    pub months: Vec<Month>,
    /// What happened, newest last.
    pub news: Vec<(u32, String)>,
    pub first_rent: Option<u32>,
    pub first_payout: Option<u32>,
    pub money_back: Option<u32>,
    pub sale: Option<Money>,
    /// Where the economy stands: 0 is normal, -1 as bad as at the bottom after 2008.
    pub swing: f64,
    /// Home prices against their long-run path. They follow the economy slowly.
    pub home_level: f64,
    /// Taken off the price of the homes to sell them faster.
    pub home_cut: f64,
    /// The least part of the owners' money that investors ask the player to bring. It follows the
    /// player's record ([`super::Holding`]) until the loan is signed.
    #[serde(default = "a_fifth")]
    pub asked: f64,
    /// The part the player would rather bring, if that is more.
    #[serde(default)]
    offered: f64,
    /// Who looks after the shops, from the list in the site's settings. Without one it is the player.
    #[serde(default)]
    pub manager: Option<usize>,
    /// How much of the attention it needs the place gets from the player, from 0 to 1.
    #[serde(default = "full")]
    pub(super) care: f64,
    /// The most the player wants to borrow, as a share of the cost.
    pub borrow_share: f64,
    /// Share of the cost the owners put aside when the loan is signed, for bad times.
    pub reserve_share: f64,
    /// What was put aside, and what is left of it. It sits in the project's account.
    reserve_full: Money,
    pub reserve: Money,
    /// Bids, studies and meetings: spent before there was a budget, and not part of it.
    pursuit: Money,
    /// The most the player and the investors have promised to put in, once there is a loan.
    promised: Option<Money>,
    /// Bills that could not be paid, by who is waiting for the money.
    #[serde(with = "by_name")]
    behind: [Money; ACCOUNTS],
    pub trouble: Option<Trouble>,
    /// What the player has put in beyond what was promised.
    pub rescued: Money,
    /// The most shops that had signed up, to notice when they walk away.
    signed: f64,
    /// Every vote is won and nothing is left to chance. For forecasts.
    pub(super) certain: bool,
    /// Extra building costs a forecast allows for, as a share of the budget for surprises.
    rough: f64,
}

fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn part(m: Money, share: f64) -> Money {
    (m as f64 * share).round() as Money
}

impl Venture {
    pub fn new(site: &'static Site, seed: u64) -> Self {
        Venture::founded(site, seed, 0, usd(site.player.cash))
    }

    /// A project that begins later in the game, with `cash` in the holding company.
    pub fn founded(site: &'static Site, seed: u64, begun: u32, cash: Money) -> Self {
        let plan = Plan::default().sensible(site);
        let mut v = Venture {
            site,
            seed,
            day: 0,
            begun,
            stage: Stage::Planning,
            left: 0,
            plan,
            budget: plan.budget(site),
            accounts: [0; ACCOUNTS],
            you: Stake::default(),
            investors: Stake::default(),
            loan: Loan::default(),
            addition: None,
            works: Loan::default(),
            trees: false,
            market: 0,
            support: 50.0,
            goodwill: 0.0,
            nuisance: 0.0,
            partners: Circle::default(),
            meetings: 0,
            early_plaza: false,
            prelet: 0.0,
            refused: None,
            build_days: 0,
            build_done: 0,
            spent: 0,
            surprises: 0,
            overrun_days: 0,
            opened: None,
            flats_let: 0.0,
            homes_sold: 0.0,
            shops_net: 0,
            flats_net: 0,
            shops: ShopDay::default(),
            taxable: 0.0,
            tax_due: 0,
            months: Vec::new(),
            news: Vec::new(),
            first_rent: None,
            first_payout: None,
            money_back: None,
            sale: None,
            swing: 0.0,
            home_level: 1.0,
            home_cut: 0.0,
            asked: site.player.asks(0),
            offered: 0.0,
            manager: None,
            care: 1.0,
            borrow_share: 1.0,
            reserve_share: 0.0,
            reserve_full: 0,
            reserve: 0,
            pursuit: 0,
            promised: None,
            behind: [0; ACCOUNTS],
            trouble: None,
            rescued: 0,
            signed: 0.0,
            certain: false,
            rough: 0.0,
        };
        v.wire(cash);
        v.record();
        v
    }

    // ---- books ------------------------------------------------------------

    pub fn balance(&self, a: Account) -> Money {
        self.accounts[a as usize]
    }

    pub(super) fn pay(&mut self, from: Account, to: Account, amount: Money) {
        self.accounts[from as usize] -= amount;
        self.accounts[to as usize] += amount;
    }

    /// Bring money into the holding company from the player's other projects, or send it there.
    pub(super) fn wire(&mut self, amount: Money) {
        self.pay(Account::Outside, Account::Holding, amount);
    }

    /// What this project has made the player, or cost them. Money that came from outside or from
    /// other projects does not count.
    fn gain(&self) -> Money {
        self.balance(Account::Holding) + self.balance(Account::Outside) - self.tax_due
    }

    /// How much more of the player's money it may still ask for: their part of the building work,
    /// or of what the owners promised.
    pub fn claim(&self) -> Money {
        match self.stage {
            Stage::Planning | Stage::Refused | Stage::Sold | Stage::Lost => 0,
            s if s <= Stage::Closing => self.still_to_pay(),
            _ => part(self.still_promised(), self.share()),
        }
    }

    /// Is nothing going to happen until the player decides something?
    pub fn asks(&self) -> bool {
        self.trouble.is_some() || matches!(self.stage, Stage::Planning | Stage::Refused | Stage::Ready)
    }

    /// Money is only ever moved, so this is always zero.
    pub fn imbalance(&self) -> Money {
        self.accounts.iter().sum()
    }

    pub fn date(&self) -> Date {
        self.date_on(self.day)
    }

    pub fn date_on(&self, day: u32) -> Date {
        Date::after(self.site.start.0, (self.begun + day) as u64)
    }

    pub(super) fn tell(&mut self, text: impl Into<String>) {
        if !self.certain {
            self.news.push((self.day, text.into()));
        }
    }

    /// A number from 0 to 1 that only depends on the seed, the day and what it is for.
    pub(super) fn dice(&self, what: u64) -> f64 {
        (philox2(self.seed, self.day as u64, what, 0x517e).0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn holding_can_pay(&self, need: Money) -> Outcome {
        let have = self.balance(Account::Holding);
        if have < need { Err(Refusal::Short { need, have }) } else { Ok(()) }
    }

    /// Call capital for the project: the player's share and the investors'. If the holding
    /// company runs dry the investors cover for it, and own that much more. Nobody pays more
    /// than they promised; what is still missing after that is returned.
    fn call(&mut self, wanted: Money) -> Money {
        let amount = wanted.min(self.still_promised()).max(0);
        if amount == 0 {
            return wanted.max(0);
        }
        // Investors join once the council has approved the plan. Until then it is all the player's.
        let joined = self.stage >= Stage::Design;
        let all = self.you.paid_in + self.investors.paid_in + amount;
        let aim = if joined { part(all, self.share()) - self.you.paid_in } else { amount };
        let mine = aim.clamp(0, amount).min(self.balance(Account::Holding).max(0));
        for (from, sum) in [(Account::Holding, mine), (Account::Investors, amount - mine)] {
            self.pay(from, Account::Project, sum);
            let stake = if from == Account::Holding { &mut self.you } else { &mut self.investors };
            stake.paid_in += sum;
            stake.capital += sum;
        }
        wanted - amount
    }

    /// What the owners can still be asked for. Without a loan nothing has been agreed yet.
    pub fn still_promised(&self) -> Money {
        self.promised.map_or(Money::MAX / 4, |p| (p - self.you.paid_in - self.investors.paid_in).max(0))
    }

    /// Cash in the project's account that has not been put aside.
    fn free(&self) -> Money {
        (self.balance(Account::Project) - self.reserve - self.addition.map_or(0, |a| a.cash)).max(0)
    }

    /// Everything the project owes the bank.
    pub fn debt(&self) -> Money {
        self.loan.owed + self.works.owed
    }

    /// Make sure the project can pay this much: from its cash, then what was put aside, then its
    /// owners. Returns what cannot be found.
    fn find(&mut self, amount: Money) -> Money {
        let missing = (amount - self.free()).max(0);
        let aside = missing.min(self.reserve);
        self.reserve -= aside;
        self.call(missing - aside)
    }

    /// Hand cash from the project to its owners: preferred return, then capital, then profit.
    fn share_out(&mut self, amount: Money) {
        let mut left = amount.min(self.balance(Account::Project)).max(0);
        if left == 0 {
            return;
        }
        for step in 0..2 {
            let owed = |s: &Stake| if step == 0 { s.preferred } else { s.capital };
            let (a, b) = (owed(&self.you), owed(&self.investors));
            let pot = left.min(a + b);
            if pot > 0 {
                let mine = part(pot, a as f64 / (a + b) as f64).min(a).max(pot - b);
                self.hand_out(mine, pot - mine, step);
                left -= pot;
            }
        }
        if left > 0 {
            let owned = self.you.paid_in as f64 / (self.you.paid_in + self.investors.paid_in).max(1) as f64;
            let promote = self.site.player.promote;
            let mine = part(left, promote + (1.0 - promote) * owned);
            self.hand_out(mine, left - mine, 2);
        }
        if self.first_payout.is_none() {
            self.first_payout = Some(self.day);
            self.tell("The project has paid its owners for the first time.");
        }
        if self.money_back.is_none() && self.investors.received >= self.investors.paid_in && self.you.received >= self.you.paid_in {
            self.money_back = Some(self.day);
            self.tell("Everybody has their original money back. From here on it is profit.");
        }
    }

    fn hand_out(&mut self, mine: Money, theirs: Money, step: u32) {
        self.pay(Account::Project, Account::Holding, mine);
        self.pay(Account::Project, Account::Investors, theirs);
        for (s, m) in [(&mut self.you, mine), (&mut self.investors, theirs)] {
            s.received += m;
            match step {
                0 => s.preferred -= m,
                1 => s.capital -= m,
                _ => {}
            }
        }
    }

    // ---- what the player can do -------------------------------------------

    /// Change the plan. Once the council has voted this breaks a promise, and once there is a
    /// loan it is too late.
    pub fn revise(&mut self, plan: Plan) -> Outcome {
        let plan = plan.sensible(self.site);
        if plan == self.plan {
            return Ok(());
        }
        if self.stage > Stage::Ready {
            return Err(Refusal::NotNow);
        }
        if self.stage >= Stage::Design {
            // Only what the council would not have to vote on again.
            if plan.fit(self.site) < self.plan.fit(self.site) || plan.keep_school != self.plan.keep_school {
                self.goodwill -= 15.0;
                self.support = (self.support - 10.0).max(0.0);
                self.tell("You changed the plan the council had approved. The neighbors feel let down.");
            }
        }
        self.plan = plan;
        self.budget = plan.budget(self.site);
        Ok(())
    }

    /// Bid for the site, or go back to the council after a refusal.
    pub fn submit(&mut self) -> Outcome {
        match self.stage {
            Stage::Planning => {
                let cost = usd(self.site.pursuit.bid);
                self.holding_can_pay(cost)?;
                self.pursue(cost);
                self.enter(Stage::Selection, self.site.days.selection);
                self.tell(if self.site.land.ready { "Your offer is with the seller." } else { "Your proposal is with the city." });
                Ok(())
            }
            Stage::Refused => {
                if let Some((plan, until)) = self.refused
                    && plan == self.plan
                    && self.day < until
                {
                    return Err(Refusal::SamePlan { days: until - self.day });
                }
                let cost = usd(0.4 * self.site.pursuit.rezoning);
                self.holding_can_pay(cost)?;
                self.pursue(cost);
                self.enter(Stage::Rezoning, self.site.days.rezoning * 2 / 3);
                self.tell("A new application is with the council.");
                Ok(())
            }
            _ => Err(Refusal::NotNow),
        }
    }

    fn pursue(&mut self, cost: Money) {
        self.pursuit += cost;
        self.bill(cost, Account::Bills);
    }

    /// Invite the neighbors, listen, and answer their questions.
    pub fn meet(&mut self) -> Outcome {
        if self.stage > Stage::Building {
            return Err(Refusal::NotNow);
        }
        let cost = usd(self.site.pursuit.meeting);
        self.holding_can_pay(cost)?;
        self.pursue(cost);
        // The first round is news; by the fourth everyone has said what they had to say.
        let gain = [5.0, 3.0, 2.0].get(self.meetings as usize).copied().unwrap_or(0.5);
        self.meetings += 1;
        self.goodwill += gain;
        self.support = (self.support + 0.5 * gain).min(100.0);
        self.tell("You held a round of community meetings.");
        Ok(())
    }

    /// Open the plaza to markets and events while the rest is still being built.
    pub fn open_plaza_early(&mut self) -> Outcome {
        if self.early_plaza {
            return Err(Refusal::Already);
        }
        if self.stage != Stage::Building || self.progress() < 0.3 {
            return Err(Refusal::NotNow);
        }
        let cost = usd(self.site.pursuit.early_plaza);
        self.holding_can_pay(part(cost, self.share()))?;
        self.pursuit += cost;
        self.promised = self.promised.map(|p| p + cost);
        self.bill(cost, Account::Builders);
        self.early_plaza = true;
        self.goodwill += 7.0;
        self.tell("The plaza is open for its first farmers' market.");
        Ok(())
    }

    /// The most a bank would lend for the building work today.
    pub fn loan_offer(&self) -> Money {
        let l = &self.site.loan;
        let share = l.to_cost + (l.to_cost_let - l.to_cost) * (self.prelet / 0.5).min(1.0);
        part(self.budget.to_fund(), share - self.caution())
    }

    /// What the player will borrow: what the bank offers, or less if they are careful.
    pub fn loan_wanted(&self) -> Money {
        self.loan_offer().min(part(self.budget.to_fund(), self.borrow_share))
    }

    /// Borrow at most this share of the cost. The owners bring the rest.
    pub fn borrow_at_most(&mut self, share: f64) -> Outcome {
        if self.stage > Stage::Ready {
            return Err(Refusal::NotNow);
        }
        self.borrow_share = share.clamp(0.3, 1.0);
        Ok(())
    }

    /// The player's part of the money the owners bring.
    pub fn share(&self) -> f64 {
        self.asked.max(self.offered)
    }

    /// Bring this part of the owners' money, and own that much of the project. Investors do not take less than they ask for.
    pub fn bring(&mut self, share: f64) -> Outcome {
        if self.stage > Stage::Ready {
            return Err(Refusal::NotNow);
        }
        self.offered = share.clamp(0.0, self.site.player.most);
        Ok(())
    }

    /// Has the first building loan been paid off, with nobody hurt?
    pub fn proven(&self) -> bool {
        match self.stage {
            Stage::Open => self.loan.permanent || self.loan.owed == 0,
            Stage::Sold => self.investors.received >= self.investors.paid_in,
            _ => false,
        }
    }

    /// How much less of a property's price banks lend in bad times.
    fn caution(&self) -> f64 {
        self.site.swings.lending * (-self.swing).max(0.0)
    }

    /// Interest on a building loan today. It follows the central bank up in booms and down in
    /// recessions, though the banks' own margins eat part of the fall.
    pub fn building_rate(&self) -> f64 {
        self.site.loan.rate + self.site.swings.building_rate * self.swing
    }

    /// Interest on a new long-term loan: up in booms with every other rate, and up in
    /// recessions because lenders are afraid.
    pub fn permanent_rate(&self) -> f64 {
        self.site.loan.permanent_rate + self.site.swings.permanent_rate * self.swing.abs()
    }

    /// Put aside a share of the cost for bad times. The owners pay it in when the loan is signed.
    pub fn set_reserve(&mut self, share: f64) -> Outcome {
        if self.stage > Stage::Ready {
            return Err(Refusal::NotNow);
        }
        self.reserve_share = share.clamp(0.0, 0.2);
        Ok(())
    }

    /// Money the owners will put aside when the loan is signed.
    pub fn reserve_wanted(&self) -> Money {
        part(self.budget.to_fund(), self.reserve_share)
    }

    /// Capital still to come from the player once that loan is signed.
    pub fn still_to_pay(&self) -> Money {
        (part(self.equity(), self.share()) - self.you.paid_in).max(0)
    }

    /// Everything the owners have to bring if the loan is signed today.
    pub fn equity(&self) -> Money {
        self.budget.to_fund() - self.loan_wanted() + self.reserve_wanted() + self.pursuit
    }

    /// Sign the construction loan.
    pub fn close_loan(&mut self) -> Outcome {
        if self.stage != Stage::Ready {
            return Err(Refusal::NotNow);
        }
        self.holding_can_pay(self.still_to_pay())?;
        self.enter(Stage::Closing, self.site.days.closing);
        Ok(())
    }

    /// Yearly income of the finished project as a lender would count it: shops, flats.
    pub fn income(&self) -> (f64, f64) {
        let s = self.site;
        if self.opened.is_none() || self.stage > Stage::Open {
            return (0.0, 0.0);
        }
        let empty = (self.shops.bays - self.shops.let_bays) as f64 * s.shops.bay * s.site.tax_per_empty_shop;
        let shops = dollars(self.shops.rent) * 365.0 * (1.0 - self.manager_fee() - self.wasted()) - empty;
        let flats = self.flats_let * self.flat_rent() * 12.0 * (1.0 - s.flats.running);
        (shops, flats)
    }

    /// Rents rise by 2.5% a year from the day the game begins.
    pub fn rent_level(&self) -> f64 {
        (1.0 + INFLATION).powf(self.day as f64 / 365.0)
    }

    /// Monthly rent of a flat.
    pub(super) fn flat_rent(&self) -> f64 {
        self.site.flats.rent * self.rent_level() * (self.site.swings.flat_rent * self.swing).exp()
    }

    /// Price of a townhome today.
    pub fn home_price(&self) -> f64 {
        self.site.townhomes.price * self.rent_level() * self.home_level * (1.0 - self.home_cut)
    }

    /// What a dealer would give for the homes that have not been sold.
    fn unsold_homes(&self) -> f64 {
        (self.plan.townhomes as f64 - self.homes_sold) * self.home_price() * 0.85
    }

    /// What the project would sell for today, homes waiting for a buyer included.
    pub fn value(&self) -> Money {
        let s = self.site;
        match self.stage {
            Stage::Open => {
                let (shops, flats) = self.income();
                let feel = (s.swings.values * self.swing).exp();
                let rising = self.addition.map_or(0, |a| part(a.spent, 0.8) + a.cash);
                usd((shops.max(0.0) / s.shops.cap_rate + flats / s.flats.cap_rate) * feel + self.unsold_homes()) + rising
            }
            Stage::Sold | Stage::Lost => 0,
            // Until then it is worth what has gone into it, at best.
            s if s >= Stage::Clearing => part(self.budget.land + self.spent, 0.8),
            _ => 0,
        }
    }

    /// The long-term loan a bank would make on today's income.
    pub fn permanent_offer(&self) -> Money {
        let l = &self.site.loan;
        let (shops, flats) = self.income();
        let by_value = part(self.value() - usd(self.unsold_homes()), l.permanent_to_value - self.caution());
        let by_income = usd((shops + flats).max(0.0) / l.permanent_cover / (12.0 * monthly_payment(self.permanent_rate(), l.permanent_years)));
        by_value.min(by_income).max(0)
    }

    /// Swap the building loan for a long-term one. What is left over goes to the owners.
    pub fn refinance(&mut self) -> Outcome {
        if self.addition.is_some() {
            return Err(Refusal::Works);
        }
        if !self.can_refinance() {
            return Err(Refusal::NotNow);
        }
        let short = self.short_of_new_loan();
        if short > 0 {
            return Err(Refusal::NotEnoughIncome { short });
        }
        self.take_permanent();
        Ok(())
    }

    /// Is there a building loan that a long-term one could take the place of?
    pub fn can_refinance(&self) -> bool {
        self.stage == Stage::Open && self.addition.is_none() && (self.works.owed > 0 || self.loan.owed > 0 && !self.loan.permanent)
    }

    /// The day the next building loan has to be paid back, if there is one.
    pub fn next_due(&self) -> Option<u32> {
        [self.loan, self.works].iter().filter(|l| l.owed > 0 && !l.permanent).map(|l| l.due).min()
    }

    /// How far a new long-term loan and the project's own cash would fall short of paying off
    /// the loan and any bills.
    pub fn short_of_new_loan(&self) -> Money {
        let offer = self.permanent_offer();
        (self.debt() + part(offer, self.site.loan.fee) + self.behind() - offer - self.reserve - self.spare()).max(0)
    }

    fn take_permanent(&mut self) {
        let offer = self.permanent_offer();
        let fee = part(offer, self.site.loan.fee);
        // Nothing has to be put aside any more.
        self.reserve = 0;
        self.pay(Account::Bank, Account::Project, offer);
        self.pay(Account::Project, Account::Bank, self.debt() + fee);
        self.works = Loan::default();
        let l = &self.site.loan;
        self.loan = Loan {
            limit: offer,
            owed: offer,
            rate: self.permanent_rate(),
            due: self.day + 3650,
            permanent: true,
            payment: part(offer, monthly_payment(self.permanent_rate(), l.permanent_years)),
            ..Loan::default()
        };
        self.catch_up();
        self.trouble = None;
        self.tell("The old loan is paid off, and a long-term loan is in place.");
        let spare = self.spare();
        self.share_out(spare);
    }

    /// Cash the project does not need for the next few months.
    fn spare(&self) -> Money {
        (self.free() - 3 * self.loan.payment - usd(100_000.0)).max(0)
    }

    /// What the owners would share after a sale: price less costs and the loan.
    pub fn sale_proceeds(&self) -> Money {
        part(self.value(), 0.98) - self.debt() - self.behind() - self.grant_at_risk() + self.balance(Account::Project)
    }

    pub fn sell(&mut self) -> Outcome {
        if self.stage != Stage::Open {
            return Err(Refusal::NotNow);
        }
        if self.addition.is_some() {
            return Err(Refusal::Works);
        }
        let price = self.value();
        if self.sale_proceeds() < 0 {
            return Err(Refusal::NotEnoughIncome { short: -self.sale_proceeds() });
        }
        self.pay(Account::Customers, Account::Project, price);
        self.pay(Account::Project, Account::Bills, part(price, 0.02));
        self.pay(Account::Project, Account::Bank, self.debt());
        (self.loan, self.works) = (Loan::default(), Loan::default());
        self.reserve = 0;
        self.leave_partners();
        self.catch_up();
        self.trouble = None;
        let gain = self.you.received;
        let all = self.balance(Account::Project);
        self.share_out(all);
        // Tax on what the sale brought beyond the player's own money.
        let profit = (self.you.received - gain - (self.you.paid_in - gain).max(0)).max(0);
        self.tax_due += part(profit, self.site.player.gains_tax);
        self.sale = Some(price);
        self.enter(Stage::Sold, 0);
        self.tell(format!("Sold for ${:.1} million.", dollars(price) / 1e6));
        self.record();
        Ok(())
    }

    /// Every home is sold: the owners share what is left, and the project's company closes.
    fn wind_up(&mut self) {
        self.staff_costs();
        self.reserve = 0;
        self.trouble = None;
        let all = self.balance(Account::Project);
        self.share_out(all);
        self.sale = Some(0);
        self.enter(Stage::Sold, 0);
        self.tell("Every home is sold and the loan is paid off. The owners have shared what was left, and the project is finished.");
        self.record();
    }

    // ---- building more after opening day ------------------------------------

    /// How the owners would split a call for this much: the player first, then the investors.
    fn split(&self, amount: Money) -> (Money, Money) {
        let all = self.you.paid_in + self.investors.paid_in + amount;
        let mine = (part(all, self.share()) - self.you.paid_in).clamp(0, amount);
        (mine, amount - mine)
    }

    /// Have the owners put in money on top of what they promised. The player's part has to be there.
    fn add_capital(&mut self, amount: Money) -> Outcome {
        self.holding_can_pay(self.split(amount).0)?;
        self.promised = self.promised.map(|p| p.max(self.you.paid_in + self.investors.paid_in) + amount);
        self.call(amount);
        Ok(())
    }

    /// What it would cost to turn the village into `plan`, and who pays.
    pub fn quote(&self, plan: Plan) -> Quote {
        let s = self.site;
        let mut b = plan.budget(s).minus(&self.plan.budget(s));
        b.finance = 0;
        let days = (plan.build_months(s, b.building()) * MONTH as f64) as u32;
        let share = (s.loan.to_cost - self.caution()).min(self.borrow_share);
        // The loan pays its own interest, so its size and its cost depend on each other.
        for _ in 0..4 {
            let years = (days + s.more.permits) as f64 / 365.0;
            b.finance = part(b.to_fund(), share * (s.loan.fee + 0.45 * years * self.building_rate()));
        }
        let cost = b.to_fund();
        let loan = part(cost, share);
        let (you, investors) = self.split(cost - loan);
        let flats = (plan.flat_count(s) - self.plan.flat_count(s)) as f64;
        let rent = (plan.floor_space(s) - self.plan.floor_space(s)) * s.shops.rent * self.rent_level() + flats * self.flat_rent() * 12.0;
        let homes = (plan.townhomes - self.plan.townhomes) as f64;
        Quote {
            budget: b,
            cost,
            loan,
            you,
            investors,
            days: days + s.more.permits,
            rent: usd(rent),
            sales: usd(homes * self.home_price() * (1.0 - s.townhomes.selling)),
            support: plan.welcome(s) - self.plan.welcome(s),
        }
    }

    /// May this be added to the village today? The money is a separate question.
    pub fn can_add(&self, plan: Plan) -> Outcome {
        if self.stage != Stage::Open {
            return Err(Refusal::NotNow);
        }
        if plan.sensible(self.site) != plan || plan == self.plan {
            return Err(Refusal::NoRoom);
        }
        if self.trouble.is_some() || self.behind() > 0 {
            return Err(Refusal::Trouble);
        }
        if self.addition.is_some() {
            return Err(Refusal::Works);
        }
        if self.works.owed > 0 || self.loan.owed > 0 && !self.loan.permanent {
            return Err(Refusal::FirstLoan);
        }
        Ok(())
    }

    /// Build one more building or row of homes. The owners pay their part now, and the bank lends
    /// the rest as the work gets done.
    pub fn add(&mut self, plan: Plan) -> Outcome {
        self.can_add(plan)?;
        let s = self.site;
        let q = self.quote(plan);
        let equity = q.cost - q.loan;
        self.add_capital(equity)?;
        // As for the first loan, the owners also promise a little more in case it is needed.
        self.promised = self.promised.map(|p| p + part(equity, s.player.standby));
        self.works = Loan { limit: q.loan, rate: self.building_rate(), due: self.day + s.loan.months * MONTH, ..Loan::default() };
        self.addition = Some(Addition { plan, budget: q.budget, permits: s.more.permits, done: 0, days: q.days - s.more.permits, spent: 0, cash: equity, prelet: 0.0 });
        self.works_bill(part(q.loan, s.loan.fee), Account::Bank);
        self.tell(format!("You are building more. Your part was {}, and the bank lends up to {}.", money(q.you), money(q.loan)));
        Ok(())
    }

    fn borrow_for_works(&mut self, amount: Money) {
        self.pay(Account::Bank, Account::Project, amount);
        self.works.owed += amount;
    }

    /// Pay for the new building: the owners' money first, then the bank's, then like any bill.
    fn works_bill(&mut self, amount: Money, to: Account) {
        let mut left = amount;
        if let Some(a) = &mut self.addition {
            let own = left.min(a.cash);
            a.cash -= own;
            left -= own;
            self.pay(Account::Project, to, own);
        }
        let lent = left.min(self.works.limit - self.works.owed).max(0);
        self.borrow_for_works(lent);
        self.pay(Account::Project, to, lent);
        self.bill(left - lent, to);
    }

    /// Interest on the loan for the new building, borrowed from the loan itself while there is room.
    fn works_interest(&mut self) {
        if self.works.owed == 0 {
            if self.addition.is_none() {
                self.works = Loan::default();
            }
            return;
        }
        self.works.rate = self.building_rate();
        let due = part(self.works.owed, self.works.rate * MONTH as f64 / 365.0);
        if self.day < self.works.grace {
            let short = (due - self.free()).max(0);
            self.borrow_for_works(short);
        }
        self.works_bill(due, Account::Bank);
        self.taxable -= if self.addition.is_none() { dollars(due) * self.owned() } else { 0.0 };
    }

    /// What finishing the new building takes beyond what has been set aside and lent for it.
    fn addition_to_finish(&self) -> Money {
        let Some(a) = &self.addition else { return 0 };
        let left = 1.0 - curve(a.progress());
        let work = part(a.budget.building() + a.budget.developer_fee + a.budget.soft, left);
        let interest = part(self.works.owed + work / 2, self.works.rate * a.days_left() as f64 / 365.0);
        (work + interest - a.cash - (self.works.limit - self.works.owed)).max(0)
    }

    /// A day's work on the new building.
    fn build_more(&mut self) {
        let Some(mut a) = self.addition else { return };
        if self.behind() > 0 {
            // Nobody works for nothing.
            return;
        }
        let b = a.budget;
        if self.day % MONTH == 0 {
            a.prelet = self.sign_up(a.prelet);
            self.addition = Some(a);
        }
        if a.permits > 0 {
            a.permits -= 1;
            self.addition = Some(a);
            self.works_bill(part(b.soft, 0.6 / self.site.more.permits as f64), Account::Bills);
            return;
        }
        let before = curve(a.progress());
        a.done += 1;
        let share = curve(a.progress()) - before;
        a.spent += part(b.building(), share);
        self.addition = Some(a);
        self.works_bill(part(b.building(), share), Account::Builders);
        self.works_bill(part(b.soft, 0.4 * share), Account::Bills);
        self.works_bill(part(b.developer_fee, share), Account::Development);
        if self.certain {
            self.works_bill(part(b.contingency, self.rough * share), Account::Builders);
        } else if self.day % MONTH == 0 && self.dice(7) < 0.16 {
            let extra = part(b.building(), 0.004 + 0.012 * self.dice(8));
            self.works_bill(extra, Account::Builders);
            self.tell(format!("The builders hit a problem: {} extra.", money(extra)));
        }
        if a.done >= a.days {
            // Nothing is ever left of the owners' money, because it goes first.
            self.addition = None;
            self.plan = a.plan;
            self.budget = self.budget.plus(&b);
            self.prelet = a.prelet;
            self.tell("The new building is finished. Now it has to fill.");
        }
    }

    /// The loan for the new building has to be paid back.
    fn works_loan_is_due(&mut self) {
        let l = &self.site.loan;
        if self.short_of_new_loan() == 0 {
            self.take_permanent();
        } else if !self.works.extended && self.debt() <= part(self.value(), l.extension_to_value) {
            self.works.extended = true;
            self.works.due = self.day + l.extension_months * MONTH;
            self.trouble = self.trouble.filter(|t| !t.loan_due);
            self.bill(part(self.works.owed, l.extension_fee), Account::Bank);
            self.tell("The loan for the new building has run out. The bank still trusts the project and gives you one more year.");
        } else if !self.trouble.is_some_and(|t| t.loan_due) {
            let since = self.trouble.map_or(self.day, |t| t.since);
            self.trouble = Some(Trouble { since, until: self.day + PATIENCE, loan_due: true });
            self.tell(format!("The loan for the new building is due, and a new one would fall {} short. The bank takes the village in {PATIENCE} days unless you find a way out.", money(self.short_of_new_loan())));
        }
    }

    // ---- improving the village ----------------------------------------------

    /// Make sure the project can pay for an improvement. The owners add what is missing.
    pub fn afford(&mut self, cost: Money) -> Outcome {
        if self.stage != Stage::Open {
            return Err(Refusal::NotNow);
        }
        if self.trouble.is_some() || self.behind() > 0 {
            return Err(Refusal::Trouble);
        }
        let missing = (cost - self.free()).max(0);
        self.add_capital(missing)
    }

    /// What an improvement would take out of the player's own pocket today.
    pub fn own_part(&self, cost: Money) -> Money {
        self.split((cost - self.free()).max(0)).0
    }

    /// Shade trees and benches along the sidewalks.
    pub fn plant_trees(&mut self) -> Outcome {
        if self.trees {
            return Err(Refusal::Already);
        }
        let cost = usd(self.site.more.trees);
        self.afford(cost)?;
        self.bill(cost, Account::Builders);
        self.trees = true;
        self.goodwill += self.site.more.trees_support;
        self.tell("New shade trees and benches line the sidewalks.");
        Ok(())
    }

    /// A year of weekly markets on the plaza.
    pub fn hold_market(&mut self) -> Outcome {
        if self.day < self.market {
            return Err(Refusal::Already);
        }
        let cost = usd(self.site.more.market);
        self.afford(cost)?;
        self.bill(cost, Account::Bills);
        self.market = self.day + self.site.more.market_days;
        self.count(Who::Street);
        self.tell("There is a market on the plaza every week for a year.");
        Ok(())
    }

    // ---- trouble ----------------------------------------------------------

    /// Bills the project has not been able to pay.
    pub fn behind(&self) -> Money {
        self.behind.iter().sum()
    }

    /// Pay late bills with whatever there is, the bank's first.
    fn catch_up(&mut self) {
        for who in [Account::Bank, Account::Builders, Account::Bills, Account::City, Account::Management, Account::Development] {
            let sum = self.behind[who as usize].min(self.free());
            self.behind[who as usize] -= sum;
            self.pay(Account::Project, who, sum);
        }
    }

    /// Money the project is short of each month as things stand.
    pub fn monthly_gap(&self) -> Money {
        if self.debt() == 0 {
            return 0;
        }
        let (shops, flats) = self.income();
        let cost = if self.loan.permanent { self.loan.payment } else { part(self.loan.owed, self.loan.rate / 12.0) };
        // While the builders are here, the loan for the new building pays its own interest.
        let cost = cost + if self.addition.is_some() { 0 } else { part(self.works.owed, self.works.rate / 12.0) };
        (cost - usd((shops + flats) / 12.0)).max(0)
    }

    /// What it would cost to finish the building work, beyond what the bank will still lend.
    fn to_finish(&self) -> Money {
        let left = 1.0 - curve(self.progress());
        let b = &self.budget;
        let work = part(b.building() - b.clearing + b.developer_fee - b.city - b.credits, left) + part(b.soft, 0.4 * left);
        let months = (self.build_days - self.build_done) as f64 / MONTH as f64;
        let interest = part(self.loan.owed + work / 2, self.loan.rate * months / 12.0);
        (work + interest - (self.loan.limit - self.loan.owed).max(0)).max(0)
    }

    /// Money that would end the trouble: enough for the late bills and the next six months, or
    /// for the gap between the loan that is due and the one a bank would give now. The first
    /// figure is the player's part, the second the investors'.
    pub fn rescue_cost(&self) -> (Money, Money) {
        let Some(t) = self.trouble else { return (0, 0) };
        let need = if t.loan_due {
            self.short_of_new_loan()
        } else {
            self.behind() + if self.stage == Stage::Open { 6 * self.monthly_gap() + self.addition_to_finish() } else { self.to_finish() + usd(50_000.0) }
        };
        // Investors who have kept their promise only add to it while there is something to save.
        let theirs = if self.value() > self.debt() + self.behind() { need / 2 } else { 0 };
        (need - theirs, theirs)
    }

    /// Put in more money than was promised, to keep the project.
    pub fn rescue(&mut self) -> Outcome {
        let Some(t) = self.trouble else { return Err(Refusal::NotNow) };
        let (mine, theirs) = self.rescue_cost();
        self.holding_can_pay(mine)?;
        for (from, sum) in [(Account::Holding, mine), (Account::Investors, theirs)] {
            self.pay(from, Account::Project, sum);
            let stake = if from == Account::Holding { &mut self.you } else { &mut self.investors };
            stake.paid_in += sum;
            stake.capital += sum;
        }
        // It comes on top of the promise, so it does not use the promise up.
        self.promised = self.promised.map(|p| p + mine + theirs);
        self.rescued += mine;
        self.tell(format!("You put in another {} to keep the project{}.", money(mine), if theirs > 0 { format!(", and your investors {}", money(theirs)) } else { ". Your investors would not".to_owned() }));
        if t.loan_due {
            self.take_permanent();
        } else {
            self.catch_up();
            // The rest is kept for the months ahead.
            self.reserve += (mine + theirs).min(self.free());
            self.trouble = None;
        }
        Ok(())
    }

    /// Would the bank rather wait than take the project?
    pub fn bank_would_wait(&self) -> bool {
        !self.eased() && self.value() >= part(self.debt(), self.site.loan.patience)
    }

    /// Has the bank given time once already?
    pub fn eased(&self) -> bool {
        self.loan.eased || self.works.eased
    }

    /// Ask the bank for a year. What the project cannot pay is added to the loan.
    pub fn ask_for_time(&mut self) -> Outcome {
        if self.trouble.is_none() {
            return Err(Refusal::NotNow);
        }
        if self.eased() {
            return Err(Refusal::Already);
        }
        if !self.bank_would_wait() {
            return Err(Refusal::BankSaysNo { worth: self.value(), owed: self.debt() });
        }
        let year = self.site.loan.extension_months * MONTH;
        let late = std::mem::take(&mut self.behind[Account::Bank as usize]) + part(self.debt(), self.site.loan.extension_fee);
        if self.works.owed > 0 {
            self.borrow_for_works(late);
        } else {
            self.borrow(late);
        }
        self.pay(Account::Project, Account::Bank, late);
        for l in [&mut self.loan, &mut self.works].into_iter().filter(|l| l.owed > 0) {
            l.eased = true;
            l.grace = self.day + year;
            l.due = l.due.max(self.day + year);
        }
        self.tell("The bank gives you a year. Interest you cannot pay is added to the loan.");
        // Builders and others still want their money.
        self.trouble = self.trouble.filter(|_| self.behind() > 0).map(|t| Trouble { loan_due: false, ..t });
        Ok(())
    }

    /// Give the project to the bank and walk away.
    pub fn give_up(&mut self) -> Outcome {
        if self.trouble.is_none() {
            return Err(Refusal::NotNow);
        }
        self.lose();
        Ok(())
    }

    /// Ask less for the homes. They sell faster, and pay the loan down sooner.
    pub fn cut_home_price(&mut self, cut: f64) {
        self.home_cut = cut.clamp(0.0, 0.2);
    }

    /// Start the clock when something could not be paid, and stop it when it has been.
    fn watch(&mut self) {
        if self.behind() > 0 {
            self.catch_up();
        }
        if self.stage == Stage::Open && self.debt() == 0 && self.behind[Account::Bank as usize] == 0 {
            // A bank that is owed nothing has nothing to take. Late bills are paid as rent comes in.
            if self.trouble.take().is_some() {
                self.tell("The bank has been paid back in full, so it cannot take the village any more.");
            }
            return;
        }
        let behind = self.behind();
        match self.trouble {
            None if behind > 0 => {
                self.trouble = Some(Trouble { since: self.day, until: self.day + PATIENCE, loan_due: false });
                self.tell(format!("The project cannot pay its bills: {} is late, and its owners have put in all they promised. The bank takes over in {PATIENCE} days unless you find a way out.", money(behind)));
            }
            Some(t) if behind == 0 && !t.loan_due => {
                self.trouble = None;
                self.tell("The project has caught up with its bills.");
            }
            // Homes that were sold in time have paid the loan that was due.
            Some(t) if behind == 0 && t.loan_due && [self.loan, self.works].iter().all(|l| l.owed == 0 || self.day < l.due) => {
                self.trouble = None;
                self.tell("The loan that was due has been paid off.");
            }
            Some(t) if self.day >= t.until => self.lose(),
            _ => {}
        }
    }

    /// The bank takes the project and auctions it. Its owners get what is left, which is seldom
    /// anything. Nothing beyond the project's own company is at stake.
    fn lose(&mut self) {
        let price = part(self.value(), self.site.loan.auction);
        self.pay(Account::Customers, Account::Project, price);
        self.reserve = 0;
        self.addition = None;
        let owed = self.debt().min(self.free());
        self.pay(Account::Project, Account::Bank, owed);
        self.catch_up();
        self.behind = [0; ACCOUNTS];
        (self.loan, self.works) = (Loan::default(), Loan::default());
        self.trouble = None;
        let left = self.free();
        self.share_out(left);
        // Lost capital counts against other profits.
        self.taxable -= dollars(self.you.capital);
        self.enter(Stage::Lost, 0);
        self.leave_partners();
        self.tell(if left > 0 {
            format!("The bank has taken the project and auctioned it for {}. After the debts, its owners share {}.", money(price), money(left))
        } else {
            "The bank has taken the project. Your holding company and its other money are safe, but what you put in is gone.".to_owned()
        });
        self.record();
    }

    // ---- odds -------------------------------------------------------------

    /// Chance that the city picks this proposal.
    pub fn selection_odds(&self) -> f64 {
        // A private seller takes the asking price.
        if self.site.land.ready {
            return 1.0;
        }
        logistic((self.plan.fit(self.site) - 45.0) / 10.0 + (self.support - 50.0) / 15.0 + 0.5)
    }

    /// Chance that the council approves the plan.
    pub fn vote_odds(&self) -> f64 {
        logistic((self.support - 46.0) / 8.0 + (self.plan.fit(self.site) - 55.0) / 12.0 + 0.6)
    }

    /// What local support does to trade in the shops and to the sale of homes.
    pub fn warmth(&self) -> f64 {
        1.0 + 0.25 * (self.support - 50.0) / 50.0
    }

    /// Share of the building work that is done.
    pub fn progress(&self) -> f64 {
        if self.stage > Stage::Building { 1.0 } else { self.build_done as f64 / self.build_days.max(1) as f64 }
    }

    pub fn bays(&self) -> u32 {
        (self.plan.floor_space(self.site) / self.site.shops.bay).round() as u32
    }

    /// Homes that find a buyer in a month, while there are any left.
    pub fn home_pace(&self) -> f64 {
        self.site.townhomes.per_month * self.warmth() * (self.site.swings.home_sales * self.swing + 8.0 * self.home_cut).exp()
    }

    // ---- a day ------------------------------------------------------------

    fn enter(&mut self, stage: Stage, days: u32) {
        self.stage = stage;
        self.left = days;
    }

    /// One day passes. `shops` is what the shops did, once there are any.
    pub fn step(&mut self, shops: ShopDay) {
        self.day += 1;
        if self.stage >= Stage::Sold {
            self.settle_taxes();
            return;
        }
        self.neighbors();
        self.check_promises();
        let w = &self.site.swings;
        self.home_level += ((w.homes * self.swing).exp() - self.home_level) / w.home_days;
        let daily = self.site.player.preferred / 365.0;
        for s in [&mut self.you, &mut self.investors] {
            s.preferred += part(s.capital, daily);
        }
        match self.stage {
            Stage::Planning | Stage::Refused | Stage::Ready | Stage::Sold | Stage::Lost => {}
            Stage::Building => self.build(),
            Stage::Open => self.trade(shops),
            Stage::Design => {
                // Architects are paid as they draw.
                let days = self.design_days();
                self.bill(part(self.budget.soft, 0.6 / days as f64), Account::Bills);
                self.wait();
            }
            _ => self.wait(),
        }
        if matches!(self.stage, Stage::Design | Stage::Ready | Stage::Closing | Stage::Clearing | Stage::Building) && self.day % MONTH == 0 {
            // Chains sign early and in bulk; local shops take longer to make up their minds.
            self.prelet = self.sign_up(self.prelet);
            self.signed = self.signed.max(self.prelet);
            if self.signed - self.prelet > 0.05 {
                self.signed = self.prelet;
                self.tell(format!("Shops that had signed up are backing out. {:.0}% are left.", 100.0 * self.prelet));
            }
        }
        if self.stage >= Stage::Clearing && self.stage < Stage::Sold {
            self.watch();
        }
        self.settle_taxes();
        if self.day % MONTH == 0 {
            self.record();
        }
    }

    /// The share of unbuilt shops that has been let, a month later.
    fn sign_up(&self, mut prelet: f64) -> f64 {
        if self.site.shops.most == 0 {
            return 0.0;
        }
        let w = &self.site.swings;
        let (pace, most) = if self.plan.local_first { (0.020, 0.45) } else { (0.035, 0.65) };
        let pace = if self.helps(Who::Center) { pace * (1.0 + self.site.partners.center.signing) } else { pace };
        prelet += pace * self.pace() * self.warmth() * (w.signing * self.swing).exp() * (1.0 - prelet / most).max(0.0) * 1.5;
        // In bad times some who signed go under or change their minds before they move in.
        prelet * (1.0 - w.walk_away * (-self.swing).max(0.0))
    }

    fn design_days(&self) -> u32 {
        self.site.days.design + if self.plan.keep_school { self.site.school.extra_days } else { 0 }
    }

    fn neighbors(&mut self) {
        let mut aim = self.plan.welcome(self.site) + self.goodwill + self.voice();
        match self.stage {
            Stage::Planning | Stage::Selection => aim = 50.0 + 0.4 * (aim - 50.0),
            Stage::Clearing | Stage::Building => aim -= if self.early_plaza { 2.0 } else { 6.0 },
            Stage::Open => {
                // A lively village is popular; empty shopfronts are not.
                let empty = if self.shops.bays == 0 { 0.0 } else { 1.0 - self.shops.let_bays as f64 / self.shops.bays as f64 };
                aim += 8.0 - 25.0 * (empty - 0.15).max(0.0) - self.nuisance;
                aim -= if self.addition.is_some() { self.site.more.noise } else { 0.0 };
                aim += if self.day < self.market { self.site.more.market_support } else { 0.0 };
                aim -= self.site.managers.untidy * (1.0 - self.care);
            }
            _ => {}
        }
        self.support += (aim.clamp(0.0, 100.0) - self.support) / 120.0;
    }

    /// Pay a bill from the project, calling capital for whatever is missing. What nobody pays is
    /// late from then on.
    pub(super) fn bill(&mut self, amount: Money, to: Account) {
        let late = self.find(amount);
        self.pay(Account::Project, to, amount - late);
        self.behind[to as usize] += late;
    }

    fn wait(&mut self) {
        self.left = self.left.saturating_sub(1);
        if self.left > 0 {
            return;
        }
        let days = &self.site.days;
        match self.stage {
            Stage::Selection => {
                if self.certain || self.dice(1) < self.selection_odds() {
                    self.pursue(usd(self.site.pursuit.diligence));
                    self.enter(Stage::Diligence, days.diligence);
                    let who = if self.site.land.ready { "The seller has agreed" } else { "The city has picked you" };
                    self.tell(format!("{who}. Next come the soil, title and environmental checks."));
                } else {
                    self.enter(Stage::Planning, 0);
                    self.tell("The city picked somebody else, but their deal fell through. You can bid again.");
                }
            }
            Stage::Diligence if self.site.land.ready => {
                self.enter(Stage::Design, self.design_days());
                self.tell("The site checks out, and what you plan is allowed here, so there is no vote. Your investors are in, and the architects have started.");
            }
            Stage::Diligence => {
                self.pursue(usd(self.site.pursuit.rezoning));
                self.enter(Stage::Rezoning, days.rezoning);
                self.tell("The site checks out. Your rezoning application is in.");
            }
            Stage::Rezoning => {
                if self.certain || self.dice(2) < self.vote_odds() {
                    self.enter(Stage::Design, self.design_days());
                    self.tell("The council has approved the plan. Your investors are in, and the architects have started.");
                } else {
                    self.refused = Some((self.plan, self.day + days.refusal));
                    self.enter(Stage::Refused, 0);
                    self.tell("The council voted no. Change the plan and try again, or bring the same one back in a year.");
                }
            }
            Stage::Design => {
                self.enter(Stage::Ready, 0);
                self.tell("The drawings and permits are done. You need a loan to start building.");
            }
            Stage::Closing => {
                let limit = self.loan_wanted();
                let l = &self.site.loan;
                self.loan = Loan { limit, rate: self.building_rate(), due: self.day + l.months * MONTH, ..Loan::default() };
                let equity = self.equity();
                let aside = self.reserve_wanted();
                self.call(aside);
                (self.reserve, self.reserve_full) = (aside, aside);
                self.promised = Some(equity + part(equity - aside, self.site.player.standby));
                self.build_days = (self.plan.build_months(self.site, self.budget.building()) * MONTH as f64) as u32;
                self.draw(self.budget.land + part(limit, l.fee), Account::Bills);
                self.enter(Stage::Clearing, days.clearing);
                self.tell("The loan is signed and the land is yours. Work begins.");
            }
            Stage::Clearing => {
                self.build_clearing();
                self.enter(Stage::Building, 0);
                self.tell(if self.plan.keep_school { "The back wing is down. Restoration of the old school has begun." } else if self.site.school.floor_area > 0.0 { "The old school has been cleared. Foundations are going in." } else { "The ground is ready. Foundations are going in." });
            }
            _ => {}
        }
    }

    fn build_clearing(&mut self) {
        self.spent += self.budget.clearing;
        self.draw(self.budget.clearing, Account::Builders);
        self.build_done = 0;
    }

    /// Pay for the project: the owners' money goes in first, then the bank's.
    fn draw(&mut self, amount: Money, to: Account) {
        let equity = self.budget.to_fund() - self.loan.limit + self.reserve_full + self.pursuit;
        let in_hand = self.free().min(amount);
        let from_owners = (equity - self.you.paid_in - self.investors.paid_in).clamp(0, amount - in_hand);
        self.call(from_owners);
        let from_bank = (amount - in_hand - from_owners).min(self.loan.limit - self.loan.owed).max(0);
        self.borrow(from_bank);
        self.bill(amount, to);
    }

    fn borrow(&mut self, amount: Money) {
        self.pay(Account::Bank, Account::Project, amount);
        self.loan.owed += amount;
    }

    fn build(&mut self) {
        if self.behind() > 0 {
            // Nobody works for nothing.
            self.overrun_days += 1;
            if self.day % MONTH == 0 {
                self.interest();
            }
            return;
        }
        let before = curve(self.progress());
        self.build_done += 1;
        let share = curve(self.progress()) - before;
        let b = self.budget;
        let work = part(b.building() - b.clearing, share);
        self.spent += work;
        // The city and the buyers of the tax credits pay as the work gets done.
        let grants = part(b.city, share);
        let credits = part(b.credits, share);
        self.pay(Account::City, Account::Project, grants);
        self.pay(Account::Investors, Account::Project, credits);
        self.draw(work, Account::Builders);
        self.draw(part(b.soft, 0.4 * share), Account::Bills);
        self.draw(part(b.contingency, self.rough * share), Account::Builders);
        self.draw(part(b.developer_fee, share), Account::Development);
        if self.day % MONTH == 0 {
            self.interest();
            self.staff_costs();
            if !self.certain {
                self.trouble();
            }
        }
        if self.build_done >= self.build_days {
            self.opened = Some(self.day);
            self.enter(Stage::Open, 0);
            self.goodwill += 4.0;
            let next = match (self.plan.buildings > 0, self.plan.homes(self.site) > 0) {
                (true, true) => "The shops and homes now have to fill.",
                (true, false) => "The shops now have to fill.",
                _ => "The homes now have to find buyers.",
            };
            self.tell(format!("{} is open. {next}", self.site.name));
            self.start_clocks();
        }
    }

    /// Things that go wrong on building sites.
    fn trouble(&mut self) {
        // Old buildings hide more surprises.
        let old = if self.plan.keep_school { 1.3 } else { 1.0 };
        if self.dice(3) < 0.16 * old {
            let extra = part(self.budget.building(), 0.004 + 0.012 * self.dice(4));
            self.surprises += extra;
            self.draw(extra, Account::Builders);
            let over = self.surprises > self.budget.contingency;
            self.tell(format!("The builders hit a problem: {} extra{}.", money(extra), if over { ", more than the budget allowed for surprises" } else { "" }));
        }
        if self.dice(5) < 0.12 {
            let days = 6 + (24.0 * self.dice(6)) as u32;
            self.build_days += days;
            self.overrun_days += days;
            self.goodwill -= days as f64 / 15.0;
            self.tell(format!("Work is running {days} days late."));
        }
    }

    /// Interest on the building loan, borrowed from the loan itself while there is room.
    fn interest(&mut self) {
        self.loan.rate = self.building_rate();
        let due = part(self.loan.owed, self.loan.rate * MONTH as f64 / 365.0);
        if self.day < self.loan.grace {
            self.borrow((due - self.free()).max(0));
        }
        self.draw(due, Account::Bank);
        self.taxable -= if self.opened.is_some() { dollars(due) * self.owned() } else { 0.0 };
    }

    /// The player's two service companies have staff to pay; the rest goes to the holding company.
    fn staff_costs(&mut self) {
        for company in [Account::Development, Account::Management] {
            let fees = self.balance(company);
            let staff = part(fees, 0.6);
            self.pay(company, Account::Bills, staff);
            self.pay(company, Account::Holding, fees - staff);
            self.taxable += dollars(fees - staff);
        }
    }

    /// The player's part of the project, by money paid in.
    pub fn owned(&self) -> f64 {
        self.you.paid_in as f64 / (self.you.paid_in + self.investors.paid_in).max(1) as f64
    }

    fn trade(&mut self, shops: ShopDay) {
        let s = self.site;
        self.shops = shops;
        self.shops_net += shops.net;
        if shops.net > 0 && self.first_rent.is_none() {
            self.first_rent = Some(self.day);
            self.tell("The first rent has come in.");
        }
        let flats = self.plan.flat_count(s) as f64;
        let pace = self.warmth();
        let w = &s.swings;
        let most = flats * (1.0 - s.flats.vacancy * (-w.flat_empty * self.swing).exp());
        // Tenants leave as slowly as they come.
        let step = s.flats.per_month * pace / MONTH as f64;
        self.flats_let += (most - self.flats_let).clamp(-step, step);
        self.flats_net += usd(self.flats_let * self.flat_rent() * 12.0 / 365.0 * (1.0 - s.flats.running));
        // Homes sell faster when neighbors speak well of the place and when times are good.
        let before = self.homes_sold.floor();
        let rate = self.home_pace();
        self.homes_sold = (self.homes_sold + rate / MONTH as f64).min(self.plan.townhomes as f64);
        let sold = self.homes_sold.floor() - before;
        if sold > 0.0 {
            let price = usd(sold * self.home_price());
            let costs = part(price, s.townhomes.selling);
            self.pay(Account::Customers, Account::Project, price);
            self.pay(Account::Project, Account::Bills, costs);
            // The newest loan is the first to be paid off.
            let to_works = (price - costs).min(self.works.owed);
            self.pay(Account::Project, Account::Bank, to_works);
            self.works.owed -= to_works;
            let to_bank = if self.loan.permanent { 0 } else { (price - costs - to_works).min(self.loan.owed) };
            self.pay(Account::Project, Account::Bank, to_bank);
            self.loan.owed -= to_bank;
            let made = sold * (s.townhomes.size * s.townhomes.cost * (1.0 + s.site.soft + s.site.contingency + s.player.developer_fee));
            self.taxable += (dollars(price - costs) - made) * self.owned();
        }
        self.build_more();
        if self.day % MONTH == 0 {
            self.month_end();
        }
        // Where there are only homes, nothing is left to own once they are sold.
        if self.plan.buildings == 0 && self.homes_sold >= self.plan.townhomes as f64 && self.addition.is_none() && self.debt() == 0 && self.behind() == 0 {
            self.wind_up();
        }
    }

    fn month_end(&mut self) {
        let s = self.site;
        let empty = (self.shops.bays - self.shops.let_bays) as f64 * s.shops.bay * s.site.tax_per_empty_shop / 12.0;
        let rents = self.shops_net + self.flats_net;
        self.pay(Account::Customers, Account::Project, rents.max(0));
        // In a bad month the shops cost more than they bring in.
        self.bill((-rents).max(0), Account::Bills);
        let fee = part(rents.max(0), self.manager_fee());
        self.bill(fee, if self.manager.is_some() { Account::Bills } else { Account::Management });
        let wasted = part(rents.max(0), self.wasted());
        self.bill(wasted, Account::Bills);
        self.bill(usd(empty), Account::Bills);
        self.staff_costs();
        // Buildings wear out on paper, 39 years for shops and 27.5 for flats, which lowers the tax.
        let b = &self.budget;
        let wear = dollars(b.shops + b.school) / 39.0 + dollars(b.flats) / 27.5;
        self.taxable += (dollars(rents - fee - wasted) - empty - wear / 12.0) * self.owned();
        (self.shops_net, self.flats_net) = (0, 0);

        if self.loan.permanent {
            let interest = part(self.loan.owed, self.loan.rate / 12.0);
            if self.day < self.loan.grace {
                self.borrow((self.loan.payment - self.free()).clamp(0, interest));
            }
            let pay = self.loan.payment.min(self.loan.owed + interest);
            self.bill(pay, Account::Bank);
            self.loan.owed -= pay - interest;
            self.taxable -= dollars(interest) * self.owned();
        } else if self.loan.owed > 0 {
            self.interest();
        }
        if self.loan.owed == 0 && !self.loan.permanent {
            self.loan = Loan::default();
            // Nothing has to be put aside once there is no other loan.
            if self.works.owed == 0 {
                self.reserve = 0;
            }
        }
        self.works_interest();
        // Owners wait for their money while something is being built or its loan is open.
        if (self.loan.permanent || self.loan.owed == 0) && self.addition.is_none() && self.works.owed == 0 {
            if self.day % (3 * MONTH) == 0 && self.behind() == 0 {
                let spare = self.spare();
                self.share_out(spare);
            }
        }
        if self.loan.owed > 0 && self.day >= self.loan.due {
            self.loan_is_due();
        } else if self.works.owed > 0 && self.day >= self.works.due && self.addition.is_none() {
            self.works_loan_is_due();
        }
    }

    /// The loan has to be paid back: with a new one, after one more year, or by the owners.
    fn loan_is_due(&mut self) {
        let l = &self.site.loan;
        if self.short_of_new_loan() == 0 {
            self.take_permanent();
        } else if !self.loan.extended && !self.loan.permanent && self.loan.owed <= part(self.value(), l.extension_to_value) {
            self.loan.extended = true;
            self.loan.due = self.day + l.extension_months * MONTH;
            // It counts as an answer to a loan that was already due.
            self.trouble = self.trouble.filter(|t| !t.loan_due);
            self.bill(part(self.loan.owed, l.extension_fee), Account::Bank);
            self.tell("The building loan has run out before the project earns enough for a long-term one. The bank still trusts the project and gives you one more year.");
        } else if !self.trouble.is_some_and(|t| t.loan_due) {
            let since = self.trouble.map_or(self.day, |t| t.since);
            self.trouble = Some(Trouble { since, until: self.day + PATIENCE, loan_due: true });
            self.tell(format!("The loan is due, and a new one would fall {} short. The bank takes the project in {PATIENCE} days unless you find a way out.", money(self.short_of_new_loan())));
        }
    }

    /// Does the tax year end tonight?
    pub(super) fn year_ends(&self) -> bool {
        self.date_on(self.day + 1).year != self.date().year
    }

    fn settle_taxes(&mut self) {
        let (today, before) = (self.date(), self.date_on(self.day - 1));
        if today.year != before.year && self.taxable > 0.0 {
            self.tax_due += usd(self.taxable * self.site.player.tax_rate);
            self.taxable = 0.0;
        }
        let pay = self.tax_due.min(self.balance(Account::Holding).max(0));
        self.pay(Account::Holding, Account::Taxes, pay);
        self.tax_due -= pay;
    }

    fn record(&mut self) {
        self.months.push(Month {
            day: self.day,
            player: self.gain(),
            investors: self.investors.received - self.investors.paid_in,
            loan: self.debt(),
            value: self.value(),
            holding: self.balance(Account::Holding),
            support: self.support as f32,
        });
    }
}

/// Spending starts slowly, peaks in the middle and tails off.
fn curve(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Monthly payment per dollar borrowed.
fn monthly_payment(rate: f64, years: u32) -> f64 {
    let r = rate / 12.0;
    r / (1.0 - (1.0 + r).powi(-(12 * years as i32)))
}

/// How a plan would turn out if every vote is won, nothing goes wrong and the shops fill at an
/// ordinary pace: what a developer shows their investors.
#[derive(Clone, Debug)]
pub struct Outlook {
    pub cost: Money,
    /// What the finished village would be worth, with the proceeds of the homes sold.
    pub worth: Money,
    pub player_in: Money,
    pub player_out: Money,
    pub opened: Option<u32>,
    pub first_rent: Option<u32>,
    pub first_payout: Option<u32>,
    pub money_back: Option<u32>,
    /// Yearly return on the investors' money, if it can be worked out.
    pub investor_return: Option<f64>,
    pub player_return: Option<f64>,
    pub lost: bool,
    /// What the player would have to add to what was promised.
    pub rescued: Money,
    pub months: Vec<Month>,
}

impl Venture {
    /// Play a plan forward from today, selling ten years after it opens.
    pub fn outlook(&self, plan: Plan) -> Outlook {
        self.play_out(plan, None)
    }

    /// How the plan does in a hundred slumps, from two thirds as deep as the one after 2008 to
    /// a third deeper. The economy starts to turn between two years before the building work
    /// and a year after it starts, or within a year from today once it is under way. Shops fill at different
    /// speeds, builders run over budget by different amounts, and the player does what they can.
    pub fn slump_odds(&self, plan: Plan) -> SlumpOdds {
        let runs = 100;
        let mut all: Vec<(bool, Money, Money)> = (0..runs)
            .into_par_iter()
            .map(|k| {
                let u = |what: u64| (philox2(self.seed, k, what, 0x51a9).0 >> 11) as f64 / (1u64 << 53) as f64;
                let late = if self.stage >= Stage::Building { u(1) } else { 3.0 * u(1) - 2.0 };
                let s = Slump { depth: 0.65 + 0.65 * u(0), late, rough: 1.6 * u(2), pace: 0.6 + 0.8 * u(3), empty: 0.08 * u(4) - 0.03 };
                let o = self.play_out(plan, Some(s));
                (o.lost, o.player_out - o.player_in, o.rescued)
            })
            .collect();
        let lost = all.iter().filter(|r| r.0).count() as u32;
        let added = all.iter().filter(|r| r.2 > 0).count() as u32;
        all.sort_by_key(|r| r.1);
        SlumpOdds { lost, added, typical: all[all.len() / 2].1, bad: all[all.len() / 10].1 }
    }

    fn play_out(&self, plan: Plan, slump: Option<Slump>) -> Outlook {
        let mut v = self.clone();
        v.certain = true;
        v.rough = slump.map_or(0.0, |s| s.rough);
        v.swing = if slump.is_some() { v.swing.min(0.0) } else { 0.0 };
        if slump.is_none() {
            v.home_level = 1.0;
        }
        v.news = Vec::new();
        if v.stage <= Stage::Ready {
            v.plan = plan.sensible(v.site);
            v.budget = v.plan.budget(v.site);
        }
        v.refused = None;
        let mut bays = v.bays();
        let mut worth = 0;
        let limit = v.day + 25 * 365;
        let mut began = None;
        let w = &v.site.swings;
        let mut share = v.opened.map(|_| v.shops.let_bays as f64 / v.shops.bays.max(1) as f64);
        while v.day < limit && v.stage < Stage::Sold {
            let stuck = match v.stage {
                Stage::Planning | Stage::Refused => v.submit().is_err(),
                Stage::Ready => v.close_loan().is_err(),
                _ => false,
            };
            if stuck {
                break;
            }
            if let Some(s) = slump {
                // The day the slump begins, seen from the first day of building work or today.
                // It follows a boom, as they do.
                if began.is_none() && v.stage >= Stage::Clearing {
                    let from = if self.stage >= Stage::Building { self.swing.max(-0.9) } else { 0.75 };
                    v.home_level = v.home_level.max((0.6 * w.homes * from).exp());
                    began = Some((v.day, from));
                }
                if let Some((day, from)) = began {
                    v.swing = s.depth * like_2008(from / s.depth, (v.day - day) as f64 / 365.0 - s.late);
                }
            }
            let feed = match v.opened {
                Some(day) => {
                    let most = 0.92 + w.shops_let * v.swing.min(0.0) - slump.map_or(0.0, |s| s.empty);
                    let now = share.get_or_insert(v.prelet);
                    if v.bays() != bays {
                        // A new building has opened, and the tenants it had already signed move in.
                        *now = (*now * bays as f64 + v.prelet * (v.bays() - bays) as f64) / v.bays() as f64;
                        bays = v.bays();
                    }
                    let pace = 0.07 * slump.map_or(1.0, |s| s.pace) / MONTH as f64;
                    *now += (most - *now).clamp(-pace, pace * v.warmth() * (w.signing * v.swing).exp());
                    v.ordinary_shops(day, bays, *now)
                }
                None => ShopDay::default(),
            };
            v.step(feed);
            if v.trouble.is_some() && v.ask_for_time().is_err() {
                let _ = v.rescue();
            }
            if let Some(day) = v.opened {
                if v.day % MONTH == 0 && v.can_refinance() {
                    let _ = v.refinance();
                }
                if v.day == day + 3 * 365 {
                    let homes = usd(v.homes_sold * v.site.townhomes.price * (1.0 - v.site.townhomes.selling) * 1.1);
                    worth = v.value() + homes;
                }
                if v.day >= day + 10 * 365 && v.sell().is_ok() {
                    v.step(ShopDay::default());
                }
            }
        }
        if v.stage == Stage::Sold && v.tax_due > 0 {
            v.step(ShopDay::default());
        }
        if worth == 0 && v.stage == Stage::Sold {
            worth = usd(v.homes_sold * v.home_price() * (1.0 - v.site.townhomes.selling));
        }
        v.record();
        let flow = |pick: fn(&Month) -> Money| v.months.windows(2).map(|w| dollars(pick(&w[1]) - pick(&w[0]))).collect::<Vec<_>>();
        Outlook {
            cost: v.budget.total(),
            worth,
            player_in: v.you.paid_in,
            player_out: v.balance(Account::Holding) + v.balance(Account::Outside) + v.you.paid_in,
            opened: v.opened,
            first_rent: v.first_rent,
            first_payout: v.first_payout,
            money_back: v.money_back,
            investor_return: yearly_return(&flow(|m| m.investors)),
            player_return: yearly_return(&flow(|m| m.player)),
            lost: v.stage == Stage::Lost,
            rescued: v.rescued - self.rescued,
            months: v.months,
        }
    }

    /// What the shops bring in with this share of them let.
    fn ordinary_shops(&self, opened: u32, bays: u32, share: f64) -> ShopDay {
        let s = self.site;
        let months = (self.day - opened) as f64 / MONTH as f64;
        let upstairs = if self.plan.keep_school { s.shops.building } else { 0.0 };
        let yearly = (self.plan.floor_space(s) - upstairs) * s.shops.rent + upstairs * s.shops.upstairs;
        let rent = usd(yearly * share * self.rent_level() * (s.swings.shop_rent * self.swing.min(0.0)).exp() / 365.0);
        // Tenants fit out before they start paying.
        let net = if months > 2.0 { rent } else { 0 };
        ShopDay { net, rent, let_bays: (share * bays as f64).round() as u32, bays }
    }
}

/// Where the economy stands this many years into a slump shaped like the one after 2008: down from
/// where it was to the bottom at the same speed, a year and a quarter there, four years back.
fn like_2008(from: f64, years: f64) -> f64 {
    let fall = (from + 1.0) / 0.76;
    if years < fall { from - 0.76 * years.max(0.0) } else { -(1.0 - (years - fall - 1.25) / 4.0).clamp(0.0, 1.0) }
}

/// One slump out of the many a plan is tried against.
#[derive(Clone, Copy)]
struct Slump {
    /// Against the one after 2008.
    depth: f64,
    /// Years from the start of the building work.
    late: f64,
    rough: f64,
    /// Speed at which shops fill against the usual, and the share that never does.
    pace: f64,
    empty: f64,
}

/// What a hundred slumps do to a plan.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlumpOdds {
    /// Times the bank takes the project, out of 100.
    pub lost: u32,
    /// Times the player has to put in more than they promised.
    pub added: u32,
    /// What the player is ahead by in the middle case, and in the worst tenth.
    pub typical: Money,
    pub bad: Money,
}

/// The yearly rate at which monthly flows of money are worth nothing overall.
fn yearly_return(flow: &[f64]) -> Option<f64> {
    if !flow.iter().any(|&f| f > 0.0) || !flow.iter().any(|&f| f < 0.0) {
        return None;
    }
    let worth = |yearly: f64| {
        let m = (1.0 + yearly).powf(1.0 / 12.0);
        flow.iter().rev().fold(0.0, |sum, f| sum / m + f)
    };
    let (mut lo, mut hi) = (-0.95, 3.0);
    if worth(lo) * worth(hi) > 0.0 {
        return None;
    }
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if worth(lo) * worth(mid) <= 0.0 { hi = mid } else { lo = mid }
    }
    Some(0.5 * (lo + hi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mortgage_payment_and_a_return_match_the_textbook() {
        assert!((monthly_payment(0.06, 30) - 0.0059955).abs() < 1e-6);
        let mut flow = vec![-100.0];
        flow.extend([0.0; 11]);
        flow.push(110.0);
        assert!((yearly_return(&flow).unwrap() - 0.10).abs() < 1e-6);
        assert_eq!(yearly_return(&[1.0, 2.0]), None);
    }
}
