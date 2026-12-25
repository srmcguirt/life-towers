//! Property: who owns what, what state it is in, and what it is worth.
//!
//! The unit of ownership is a floor. The unit of letting is an *office*: one to four
//! neighbouring bays (grid suites) on a floor, knocked together. An office is described
//! at its leftmost bay, its *anchor*.
//!
//! Tenants look for three things, and each sector weighs them differently:
//!
//! * **fit-out** - a kitchen for a cafe, meeting rooms for lawyers, loading space for
//!   logistics. The right one makes a tenant more productive and quicker to open; the
//!   wrong one gets in the way.
//! * **size** - a cafe wants one bay, a logistics firm three or four. Size is also a
//!   ceiling on staff, so a growing firm in a small office eventually has to move.
//! * **condition** - tired space earns less rent and holds its tenant back.
//!
//! A floor is worth its rent, less upkeep, divided by the return buyers ask for. That
//! return follows the business cycle: buyers want more when the economy is weak, so
//! prices fall further than rents do.

use serde::{Deserialize, Serialize};

use crate::config::NS;
use crate::lease::HeadLease;
use crate::shared::Workspace;
use crate::world::{ActionError, Money, Sector, TowerWorld, VACANT, cents, credits};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Owner {
    /// Somebody else: the city's other landlords.
    Market,
    Player,
}

/// What an office is fitted out for.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    /// Bare office space: serves anyone, suits nobody.
    #[default]
    Shell,
    For(Sector),
    /// Desks the player rents out by the day: nobody can lease it.
    Shared,
}

impl Fit {
    pub fn name(self) -> &'static str {
        match self {
            Fit::Shell => "Plain office",
            Fit::Shared => "Shared workspace",
            Fit::For(Sector::RetailLobby) => "Shopfront",
            Fit::For(Sector::TechStartup) => "Open-plan studio",
            Fit::For(Sector::FinanceLaw) => "Private offices",
            Fit::For(Sector::AmenityCafe) => "Commercial kitchen",
            Fit::For(Sector::Logistics) => "Dispatch room",
            Fit::For(Sector::HealthClinic) => "Treatment rooms",
            Fit::For(Sector::Consulting) => "Meeting suites",
            Fit::For(Sector::PropertyInsurance) => "Front-desk office",
        }
    }
}

/// The physical state of every suite. All bays of an office carry the same values.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Property {
    pub floor_owner: Vec<Owner>,
    /// Anchor of the office each bay belongs to.
    pub anchor: Vec<u32>,
    /// Bays in the office, stored at its anchor; 0 at every other bay.
    pub bays: Vec<u8>,
    pub fit: Vec<Fit>,
    /// 0 is derelict, 1 is as new.
    pub condition: Vec<f32>,
    /// Asking rent as a multiple of the market rent for this space. Other landlords come
    /// down on space that stays empty.
    pub ask: Vec<f32>,
    /// Days of building work left. Nobody can move in until it is zero.
    pub works: Vec<u16>,
    /// Offices on other people's floors that the player rents to sublet.
    pub held: Vec<bool>,
    pub heads: Vec<HeadLease>,
}

impl Property {
    pub fn new(suites: usize, floors: usize) -> Self {
        Property {
            floor_owner: vec![Owner::Market; floors],
            anchor: (0..suites as u32).collect(),
            bays: vec![1; suites],
            fit: vec![Fit::Shell; suites],
            condition: vec![0.5; suites],
            ask: vec![1.0; suites],
            works: vec![0; suites],
            held: vec![false; suites],
            heads: Vec::new(),
        }
    }
}

/// The player's books.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Portfolio {
    pub floors: u32,
    pub suites: u32,
    pub let_suites: u32,
    /// Market value of every floor owned.
    pub value: Money,
    /// Rent the current tenants run up per day, before upkeep and interest.
    pub rent_per_day: f64,
    /// What the shared workspaces have been making, after running costs.
    pub desks_per_day: f64,
    pub costs_per_day: f64,
    /// Offices rented from other landlords.
    pub rented_offices: u32,
}

impl TowerWorld {
    // ---- offices --------------------------------------------------------

    /// Leftmost bay of the office a suite belongs to.
    #[inline]
    pub fn anchor_of(&self, idx: usize) -> usize {
        self.property.anchor[idx] as usize
    }

    /// Bays in the office a suite belongs to.
    #[inline]
    pub fn bays_of(&self, idx: usize) -> usize {
        self.property.bays[self.anchor_of(idx)] as usize
    }

    /// Is `idx` the anchor of an office somebody could move into today?
    #[inline]
    pub fn lettable(&self, idx: usize) -> bool {
        self.property.bays[idx] > 0 && self.grid[idx] == VACANT && self.suite_built[idx] && self.property.works[idx] == 0 && self.property.fit[idx] != Fit::Shared
    }

    pub fn owner_of(&self, idx: usize) -> Owner {
        self.property.floor_owner[self.floor_slot(idx)]
    }

    pub fn is_mine(&self, idx: usize) -> bool {
        self.owner_of(idx) == Owner::Player
    }

    /// Most people an office holds.
    pub fn room(&self, idx: usize) -> u16 {
        self.cfg.firm.suite_max_heads.saturating_mul(self.bays_of(idx) as u16)
    }

    /// How well an office suits a sector: the multiplier on what its staff get done.
    /// A plain single bay in middling condition is 1.
    #[inline]
    pub fn suitability(&self, idx: usize, sector: usize) -> f32 {
        let p = &self.cfg.property;
        let at = self.anchor_of(idx);
        let fit = match self.property.fit[at] {
            Fit::Shell => 1.0,
            Fit::For(s) if s.idx() == sector => 1.0 + p.fit_bonus,
            _ => 1.0 - p.fit_penalty,
        };
        fit * self.size_factor(self.property.bays[at], sector) * (1.0 + p.condition_output * (self.property.condition[at] - 0.5))
    }

    /// Being the right size helps; each bay too many or too few beyond the first hurts.
    pub fn size_factor(&self, bays: u8, sector: usize) -> f32 {
        let p = &self.cfg.property;
        let (lo, hi) = (p.size_min[sector], p.size_max[sector]);
        let off = if bays < lo { lo - bays } else { bays.saturating_sub(hi) };
        if off == 0 { 1.0 + p.size_bonus } else { 1.0 - p.size_penalty * (off - 1) as f32 }
    }

    /// What condition and fit-out do to the rent space can command.
    #[inline]
    pub(crate) fn rent_quality(&self, anchor: usize) -> f32 {
        let p = &self.cfg.property;
        let fitted = if matches!(self.property.fit[anchor], Fit::For(_)) { 1.0 + p.fit_rent } else { 1.0 };
        fitted * (1.0 + p.condition_rent * (self.property.condition[anchor] - 0.5))
    }

    /// Going rate for a bay, before the owner's own mark-up or discount.
    pub fn market_rent(&self, idx: usize) -> f32 {
        self.floor_rent[self.floor_slot(idx)] * self.rent_quality(self.anchor_of(idx))
    }

    // ---- valuation ------------------------------------------------------

    /// Yearly return buyers ask for today.
    pub fn cap_rate(&self) -> f64 {
        let p = &self.cfg.property;
        p.cap_rate * (-(p.price_sensitivity * self.cycle.mood) as f64).clamp(-0.6, 0.6).exp()
    }

    /// Market value of the built space on a floor. Buyers count what tenants are committed
    /// to paying, as far as they trust it (see [`TowerWorld::dependable_rent`]); empty space
    /// and shared workspaces count in part, at the going rent, so an inflated asking rent
    /// adds nothing.
    pub fn floor_value(&self, slot: usize) -> Money {
        let p = &self.cfg.property;
        let (from, upkeep) = (slot * self.suites_per_floor, self.cfg.finance.maintenance_per_suite);
        let mut income = 0.0;
        for v in from..from + self.suites_per_floor {
            let bays = self.property.bays[v] as f64;
            if !self.suite_built[v] || bays == 0.0 {
                continue;
            }
            income += match self.business_at(v) {
                Some(i) => self.dependable_rent(i),
                None if self.is_shared(v) => self.market_rent(v) as f64 * bays * self.cfg.workspace.value,
                None => self.market_rent(v) as f64 * bays * p.vacant_value,
            } - upkeep * bays;
        }
        let scrap = p.scrap_value * self.cfg.finance.build_cost_per_suite * self.floor_built[slot] as f64;
        cents((income * 365.0 / self.cap_rate()).max(scrap))
    }

    pub fn buy_price(&self, slot: usize) -> Money {
        with_fee(self.floor_value(slot), 1.0 + self.cfg.property.deal_fee)
    }

    pub fn sell_price(&self, slot: usize) -> Money {
        with_fee(self.floor_value(slot), 1.0 - self.cfg.property.deal_fee)
    }

    pub fn portfolio(&self) -> Portfolio {
        let mut out = Portfolio::default();
        for slot in 0..self.floor_built.len() {
            if self.property.floor_owner[slot] != Owner::Player || self.floor_built[slot] == 0 {
                continue;
            }
            out.floors += 1;
            out.suites += self.floor_built[slot] as u32;
            out.let_suites += self.floor_occupied[slot] as u32;
            out.value += self.floor_value(slot);
        }
        for i in 0..self.pop.len() {
            if self.controls(self.pop.suite_idx[i] as usize) {
                out.rent_per_day += credits(self.rent_today(i));
            }
        }
        out.desks_per_day = self.workspaces.iter().map(|w| w.profit_avg as f64).sum();
        out.rented_offices = self.property.heads.len() as u32;
        let head_rent: Money = self.property.heads.iter().map(|h| h.rent).sum();
        out.costs_per_day = out.suites as f64 * self.cfg.finance.maintenance_per_suite + credits(self.interest_per_day() + head_rent);
        out
    }

    pub fn interest_per_day(&self) -> Money {
        (self.ledger.loan as f64 * self.cfg.property.loan_rate / 365.0).ceil() as Money
    }

    /// How much more the bank would lend against the portfolio today.
    pub fn credit_left(&self) -> Money {
        let limit = (self.portfolio().value as f64 * self.cfg.property.max_loan).floor() as Money;
        (limit - self.ledger.loan).max(0)
    }

    /// What the player would walk away with: cash plus property less debt.
    pub fn net_worth(&self) -> Money {
        self.ledger.player + self.portfolio().value - self.ledger.loan
    }

    // ---- deals ----------------------------------------------------------

    pub fn buy_floor(&mut self, slot: usize) -> Result<Money, ActionError> {
        if slot >= self.floor_built.len() {
            return Err(ActionError::OutOfBounds);
        }
        if self.floor_built[slot] == 0 {
            return Err(ActionError::NotBuilt);
        }
        if self.property.floor_owner[slot] == Owner::Player {
            return Err(ActionError::AlreadyYours);
        }
        let price = self.buy_price(slot);
        if self.sandbox {
            self.ledger.external_in += price;
        } else {
            self.need_cash(price)?;
            self.ledger.player -= price;
        }
        self.ledger.landlord += price;
        self.property.floor_owner[slot] = Owner::Player;
        // Offices the player was renting here are simply theirs now.
        let nsu = self.suites_per_floor;
        self.property.heads.retain(|h| h.office as usize / nsu != slot);
        self.property.held[slot * nsu..(slot + 1) * nsu].fill(false);
        // The last landlord's markdowns go with them: empty offices ask the going rate until
        // the player says otherwise.
        self.property.ask[slot * nsu..(slot + 1) * nsu].fill(1.0);
        Ok(price)
    }

    pub fn sell_floor(&mut self, slot: usize) -> Result<Money, ActionError> {
        if slot >= self.floor_built.len() {
            return Err(ActionError::OutOfBounds);
        }
        if self.property.floor_owner[slot] != Owner::Player {
            return Err(ActionError::NotYours);
        }
        // The bank's security walks out of the door, so it must be paid down first.
        let price = self.sell_price(slot);
        let rest = self.portfolio().value - self.floor_value(slot);
        let excess = (self.ledger.loan - (rest as f64 * self.cfg.property.max_loan) as Money).max(0);
        let payoff = excess.min(self.ledger.loan);
        if self.ledger.player + price < payoff {
            return Err(ActionError::Insufficient { need: payoff, have: self.ledger.player + price, account: "Paying down the loan" });
        }
        self.transfer_out(slot, price);
        self.pay_down(payoff);
        Ok(price)
    }

    /// What the player would have in hand after selling every floor, handing back every
    /// rented office and paying off the bank.
    pub fn worth_if_sold(&self) -> Money {
        let floors: Money = self.my_floors().map(|s| self.sell_price(s)).sum();
        let fees: Money = self.property.heads.iter().map(|h| self.hand_back_fee(h.office as usize)).sum();
        (self.ledger.player + floors - fees - self.ledger.loan).max(0)
    }

    /// Do just that. Returns the player's cash.
    pub fn sell_up(&mut self) -> Money {
        for slot in self.my_floors().collect::<Vec<_>>() {
            self.transfer_out(slot, self.sell_price(slot));
        }
        while let Some(h) = self.property.heads.first().copied() {
            let at = h.office as usize;
            let fee = self.hand_back_fee(at);
            self.ledger.player -= fee;
            self.ledger.landlord += fee;
            self.let_go(at..at + self.bays_of(at));
        }
        self.pay_down(self.ledger.loan.min(self.ledger.player.max(0)));
        if self.ledger.loan > 0 || self.ledger.player < 0 {
            // It was not enough: whoever is still owed goes without.
            self.ledger.external_in -= self.ledger.player.min(0);
            self.ledger.player = self.ledger.player.max(0);
            self.ledger.loan = 0;
        }
        self.ledger.player
    }

    fn my_floors(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.floor_built.len()).filter(|&s| self.property.floor_owner[s] == Owner::Player && self.floor_built[s] > 0)
    }

    /// Hand a floor to the other landlords. They pay from their own cash first, and
    /// outside buyers put up the rest.
    fn transfer_out(&mut self, slot: usize, price: Money) {
        let local = price.min(self.ledger.landlord.max(0));
        self.ledger.landlord -= local;
        self.ledger.external_in += price - local;
        self.ledger.player += price;
        self.property.floor_owner[slot] = Owner::Market;
        self.let_go(slot * self.suites_per_floor..(slot + 1) * self.suites_per_floor);
    }

    pub fn borrow(&mut self, amount: Money) -> Result<Money, ActionError> {
        let amount = amount.max(0);
        let room = self.credit_left();
        if amount > room {
            return Err(ActionError::Insufficient { need: amount, have: room, account: "The bank's limit on your property" });
        }
        self.ledger.loan += amount;
        self.ledger.player += amount;
        self.ledger.external_in += amount;
        Ok(amount)
    }

    /// Pay back up to `amount`, as far as cash and the loan go. Returns what was repaid.
    pub fn repay(&mut self, amount: Money) -> Money {
        let amount = amount.min(self.ledger.loan).min(self.ledger.player).max(0);
        self.pay_down(amount);
        amount
    }

    fn pay_down(&mut self, amount: Money) {
        self.ledger.loan -= amount;
        self.ledger.player -= amount;
        self.ledger.external_out += amount;
    }

    // ---- works ----------------------------------------------------------

    /// The office at `idx` if the player may have builders in it: theirs, built, empty.
    fn worksite(&self, idx: usize) -> Result<usize, ActionError> {
        if idx >= self.total_suites() {
            return Err(ActionError::OutOfBounds);
        }
        if !self.suite_built[idx] {
            return Err(ActionError::NotBuilt);
        }
        if !self.controls(idx) {
            return Err(ActionError::NotYours);
        }
        let at = self.anchor_of(idx);
        if self.grid[at] != VACANT {
            return Err(ActionError::Occupied);
        }
        if self.property.works[at] > 0 {
            return Err(ActionError::UnderWorks);
        }
        Ok(at)
    }

    pub fn fit_cost(&self, idx: usize, fit: Fit) -> Money {
        let per_bay = match fit {
            Fit::Shell => self.cfg.property.strip_cost,
            Fit::For(s) => self.cfg.property.fit_cost[s.idx()],
            Fit::Shared => self.cfg.workspace.fit_cost,
        };
        cents(per_bay as f64 * self.bays_of(idx) as f64)
    }

    pub fn renovate_cost(&self, idx: usize) -> Money {
        let wear = 1.0 - self.property.condition[self.anchor_of(idx)];
        cents(self.cfg.property.renovate_cost as f64 * wear as f64 * self.bays_of(idx) as f64)
    }

    /// Cost of knocking `idx`'s office into the one on its right, or splitting it up again.
    pub fn wall_cost(&self, bays: usize) -> Money {
        cents(self.cfg.property.wall_cost as f64 * bays as f64)
    }

    pub fn fit_out(&mut self, idx: usize, fit: Fit) -> Result<Money, ActionError> {
        let at = self.worksite(idx)?;
        if self.property.fit[at] == fit {
            return Err(ActionError::NothingToDo);
        }
        let cost = self.fit_cost(at, fit);
        self.player_spend(cost)?;
        self.start_works(at, self.cfg.property.fit_days);
        for v in at..at + self.bays_of(at) {
            self.property.fit[v] = fit;
        }
        self.works_begun(at);
        Ok(cost)
    }

    pub fn renovate(&mut self, idx: usize) -> Result<Money, ActionError> {
        let at = self.worksite(idx)?;
        if self.property.condition[at] > 0.98 {
            return Err(ActionError::NothingToDo);
        }
        let cost = self.renovate_cost(at);
        self.player_spend(cost)?;
        self.start_works(at, self.cfg.property.renovate_days);
        for v in at..at + self.bays_of(at) {
            self.property.condition[v] = 1.0;
            self.stigma[v] = 0.0;
        }
        self.works_begun(at);
        Ok(cost)
    }

    /// Keep an empty office off the market for some days.
    pub(crate) fn close_shop(&mut self, at: usize, days: u16) {
        debug_assert!(self.lettable(at));
        self.start_works(at, days);
        self.works_begun(at);
    }

    /// Would `combine(idx)` work? Returns the anchors of the two offices.
    pub fn can_combine(&self, idx: usize) -> Result<(usize, usize), ActionError> {
        let left = self.worksite(idx)?;
        // A landlord will not have their walls moved.
        if !self.is_mine(idx) {
            return Err(ActionError::NotYours);
        }
        let next = left + self.bays_of(left);
        if next / self.suites_per_floor != left / self.suites_per_floor || !self.suite_built[next] {
            return Err(ActionError::NoNeighbour);
        }
        let right = self.worksite(next)?;
        if self.bays_of(left) + self.bays_of(right) > self.cfg.property.max_bays as usize {
            return Err(ActionError::TooBig);
        }
        Ok((left, right))
    }

    /// Knock an office through into the one on its right. A fit-out survives only if
    /// both sides already had it.
    pub fn combine(&mut self, idx: usize) -> Result<Money, ActionError> {
        let (left, right) = self.can_combine(idx)?;
        let (a, b) = (self.bays_of(left), self.bays_of(right));
        let cost = self.wall_cost(a + b);
        self.player_spend(cost)?;
        let p = &mut self.property;
        let condition = (p.condition[left] * a as f32 + p.condition[right] * b as f32) / (a + b) as f32;
        let fit = if p.fit[left] == p.fit[right] { p.fit[left] } else { Fit::Shell };
        let ask = p.ask[left];
        p.bays[left] = (a + b) as u8;
        p.bays[right] = 0;
        for v in left..left + a + b {
            p.anchor[v] = left as u32;
            p.condition[v] = condition;
            p.fit[v] = fit;
            p.ask[v] = ask;
        }
        self.start_works(left, self.cfg.property.wall_days);
        self.works_begun(left);
        self.applicants.retain(|a| a.office as usize != right);
        Ok(cost)
    }

    /// Put the walls back: every bay becomes its own office.
    pub fn split(&mut self, idx: usize) -> Result<Money, ActionError> {
        let at = self.worksite(idx)?;
        if !self.is_mine(idx) {
            return Err(ActionError::NotYours);
        }
        let bays = self.bays_of(at);
        if bays == 1 {
            return Err(ActionError::NothingToDo);
        }
        let cost = self.wall_cost(bays);
        self.player_spend(cost)?;
        for v in at..at + bays {
            self.property.anchor[v] = v as u32;
            self.property.bays[v] = 1;
            self.property.works[v] = if self.sandbox { 0 } else { self.cfg.property.wall_days };
        }
        self.works_begun(at);
        Ok(cost)
    }

    /// Set the asking rent of an office, as a multiple of the going rate.
    pub fn set_ask(&mut self, idx: usize, multiple: f32) -> Result<(), ActionError> {
        if idx >= self.total_suites() {
            return Err(ActionError::OutOfBounds);
        }
        if !self.controls(idx) {
            return Err(ActionError::NotYours);
        }
        let at = self.anchor_of(idx);
        for v in at..at + self.bays_of(at) {
            self.property.ask[v] = if multiple.is_finite() { multiple.clamp(0.25, 3.0) } else { 1.0 };
        }
        Ok(())
    }

    /// Whoever was waiting for the office looks elsewhere, and the list of shared
    /// workspaces is brought into line with what offices are now fitted out as.
    fn works_begun(&mut self, at: usize) {
        self.applicants.retain(|a| a.office as usize != at);
        self.sync_workspaces();
    }

    pub(crate) fn sync_workspaces(&mut self) {
        let mut list = std::mem::take(&mut self.workspaces);
        list.retain(|w| self.property.bays[w.office as usize] > 0 && self.is_shared(w.office as usize));
        self.floor_shared.fill(0);
        for v in 0..self.total_suites() {
            if self.property.bays[v] > 0 && self.is_shared(v) {
                self.floor_shared[v / self.suites_per_floor] += self.property.bays[v] as u16;
                if !list.iter().any(|w| w.office as usize == v) {
                    list.push(Workspace { office: v as u32, price: self.cfg.workspace.price, days_open: 0, guests: 0, profit: 0, profit_avg: 0.0 });
                }
            }
        }
        self.workspaces = list;
        self.refresh_rent();
    }

    /// The player has no more say over these bays: tenants stay, everything else stops.
    pub(crate) fn let_go(&mut self, bays: std::ops::Range<usize>) {
        for v in bays.clone() {
            self.property.held[v] = false;
            self.property.ask[v] = 1.0;
            if self.property.fit[v] == Fit::Shared {
                self.property.fit[v] = Fit::Shell;
            }
        }
        self.property.heads.retain(|h| !bays.contains(&(h.office as usize)));
        self.applicants.retain(|a| !bays.contains(&(a.office as usize)));
        self.renewals.retain(|r| !bays.contains(&(r.office as usize)));
        self.sync_workspaces();
    }

    fn start_works(&mut self, at: usize, days: u16) {
        let days = if self.sandbox { 0 } else { days };
        for v in at..at + self.bays_of(at) {
            self.property.works[v] = days;
        }
    }

    pub(crate) fn need_cash(&self, cost: Money) -> Result<(), ActionError> {
        if self.ledger.player < cost {
            return Err(ActionError::Insufficient { need: cost, have: self.ledger.player, account: "Your account" });
        }
        Ok(())
    }

    /// Pay a contractor. In sandbox mode outside money pays: in and straight back out.
    pub(crate) fn player_spend(&mut self, cost: Money) -> Result<(), ActionError> {
        if self.sandbox {
            self.ledger.external_in += cost;
        } else {
            self.need_cash(cost)?;
            self.ledger.player -= cost;
        }
        self.ledger.external_out += cost;
        Ok(())
    }

    // ---- the owner's day ------------------------------------------------

    /// Does the player own most of a tower's built floors? Then its elevators are up to them.
    pub fn runs_tower(&self, tower: usize) -> bool {
        let floors = (0..self.floors).map(|f| tower * self.floors + f).filter(|&s| self.floor_built[s] > 0);
        let mine = floors.clone().filter(|&s| self.property.floor_owner[s] == Owner::Player).count();
        2 * mine > floors.count()
    }

    /// The other landlords drop the rent of offices that sit empty, and put in another
    /// elevator car where a tower is so crowded that nobody will sign.
    fn other_landlords(&mut self) {
        let l = &self.cfg.lease;
        let (cut, floor) = (l.discount_per_year / 365.0, l.deepest_discount);
        for v in 0..self.total_suites() {
            if self.property.bays[v] == 0 || !self.suite_built[v] || self.controls(v) {
                continue;
            }
            let ask = if self.grid[v] == VACANT { (self.property.ask[v] - cut).max(1.0 - floor) } else { 1.0 };
            for k in v..v + self.property.bays[v] as usize {
                self.property.ask[k] = ask;
            }
        }
        if self.tick % 90 != 0 {
            return;
        }
        let cost = cents(self.cfg.elevator.car_cost as f64);
        for t in 0..self.num_towers {
            let crowded = self.elevators[t].load > 0.85 * self.cfg.birth.max_elevator_load;
            if crowded && !self.runs_tower(t) && self.ledger.landlord >= 2 * cost {
                self.ledger.landlord -= cost;
                self.ledger.external_out += cost;
                self.tower_cars[t] += 1;
            }
        }
    }

    /// Builders, wear, upkeep and interest. When the player cannot pay, the bank sells
    /// their floors at a discount until they can. Returns the number of floors lost.
    pub(crate) fn property_day(&mut self) -> u32 {
        let nsu = self.suites_per_floor;
        for w in &mut self.property.works {
            *w = w.saturating_sub(1);
        }
        let mut mine = 0;
        let wear = self.cfg.property.wear_per_year / 365.0;
        for slot in 0..self.floor_built.len() {
            if self.property.floor_owner[slot] == Owner::Player {
                mine += self.floor_built[slot] as i64;
                for c in &mut self.property.condition[slot * nsu..(slot + 1) * nsu] {
                    *c = (*c - wear).max(0.0);
                }
            }
        }
        self.other_landlords();
        let per_suite = self.cfg.finance.maintenance_per_suite;
        let theirs = self.built_count() as i64 - mine;
        let upkeep = cents(per_suite * theirs as f64).min(self.ledger.landlord.max(0));
        self.ledger.landlord -= upkeep;
        let bill = cents(per_suite * mine as f64) + self.interest_per_day();
        let head_rent = self.head_rents();
        self.ledger.landlord += head_rent;
        self.ledger.player -= bill + head_rent;
        self.ledger.external_out += upkeep + bill;
        // The other landlords bank what they do not need.
        let spare = (self.ledger.landlord - 2 * cents(self.cfg.finance.landlord_initial)).max(0);
        self.ledger.landlord -= spare;
        self.ledger.external_out += spare;

        let mut lost = 0;
        while self.ledger.player < 0 {
            let cheapest = (0..self.floor_built.len())
                .filter(|&s| self.property.floor_owner[s] == Owner::Player && self.floor_built[s] > 0)
                .min_by_key(|&s| self.floor_value(s));
            let Some(slot) = cheapest else {
                // Nothing left to take: the bank and the caretakers write the rest off, and
                // landlords take back whatever the player was renting.
                while let Some(h) = self.property.heads.first().copied() {
                    let at = h.office as usize;
                    self.let_go(at..at + self.bays_of(at));
                }
                self.ledger.external_in -= self.ledger.player;
                self.ledger.player = 0;
                self.ledger.loan = 0;
                break;
            };
            let price = with_fee(self.floor_value(slot), 1.0 - self.cfg.property.forced_sale_discount);
            self.transfer_out(slot, price);
            lost += 1;
            // The bank keeps what it is owed on that floor.
            let due = (self.ledger.loan - (self.portfolio().value as f64 * self.cfg.property.max_loan) as Money).max(0);
            let due = due.min(self.ledger.player.max(0));
            self.pay_down(due);
        }
        lost
    }
}

fn with_fee(value: Money, factor: f64) -> Money {
    (value as f64 * factor).round() as Money
}

/// Sectors, for iterating over possible fit-outs.
pub const FITS: [Fit; NS + 2] = [
    Fit::Shell,
    Fit::For(Sector::RetailLobby),
    Fit::For(Sector::TechStartup),
    Fit::For(Sector::FinanceLaw),
    Fit::For(Sector::AmenityCafe),
    Fit::For(Sector::Logistics),
    Fit::For(Sector::HealthClinic),
    Fit::For(Sector::Consulting),
    Fit::For(Sector::PropertyInsurance),
    Fit::Shared,
];
