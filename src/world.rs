//! Persistent building grid, dense business columns and the money ledger.

use serde::{Deserialize, Serialize};

use crate::config::{NS, SimConfig};
use crate::evolve::Lineage;
use crate::fields::{ElevatorState, TravelKernel};
use crate::history::{Cycle, Date, History};
use crate::lease::{Applicant, Lease, Renewal, Terms};
use crate::property::{Fit, Owner, Property};
use crate::rng::{self, Stream};
use crate::shared::Workspace as SharedSpace;
use crate::stats::TickStats;
use crate::tick::Workspace;

pub type BusinessId = u32;
pub const VACANT: BusinessId = u32::MAX;

/// Money is integer hundredths of a credit. Every transfer debits and credits the
/// same integer, so conservation is exact rather than "within 1e-4".
/// (The handover spec used `f32` cash; that cannot meet its own conservation bound.)
pub type Money = i64;

#[inline]
pub fn cents(credits: f64) -> Money {
    (credits * 100.0).round() as Money
}

#[inline]
pub fn credits(m: Money) -> f64 {
    m as f64 / 100.0
}

#[repr(u8)]
#[derive(Copy, Clone, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Sector {
    RetailLobby = 0,
    TechStartup = 1,
    FinanceLaw = 2,
    AmenityCafe = 3,
    Logistics = 4,
    HealthClinic = 5,
    Consulting = 6,
    PropertyInsurance = 7,
}

impl Sector {
    pub const ALL: [Sector; NS] = [
        Sector::RetailLobby,
        Sector::TechStartup,
        Sector::FinanceLaw,
        Sector::AmenityCafe,
        Sector::Logistics,
        Sector::HealthClinic,
        Sector::Consulting,
        Sector::PropertyInsurance,
    ];

    #[inline]
    pub fn idx(self) -> usize {
        self as usize
    }

    #[inline]
    pub fn from_idx(i: usize) -> Sector {
        Self::ALL[i]
    }

    pub fn name(self) -> &'static str {
        match self {
            Sector::RetailLobby => "Retail",
            Sector::TechStartup => "Tech",
            Sector::FinanceLaw => "Finance & Law",
            Sector::AmenityCafe => "Cafe & Amenity",
            Sector::Logistics => "Freight Office",
            Sector::HealthClinic => "Health Clinic",
            Sector::Consulting => "Consulting & Marketing",
            Sector::PropertyInsurance => "Property & Insurance",
        }
    }
}

/// Heritable operating traits ("business DNA").
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Traits {
    /// Highest rent-to-revenue ratio the firm tolerates before it looks to move.
    pub rent_tolerance: f32,
    /// Lean-ness: divides operating cost, and slightly reduces service capacity.
    pub efficiency: f32,
    /// Output per employee; productive staff cost proportionally more.
    pub capacity_factor: f32,
    /// Share of each day's profit the owner leaves in the business instead of drawing it out.
    pub savings_rate: f32,
    /// How fast it hires when busy, and on how thin a cushion.
    pub boldness: f32,
    /// How readily it changes its ways.
    pub openness: f32,
}

impl Traits {
    pub const BASELINE: Traits = Traits { rent_tolerance: 0.35, efficiency: 1.0, capacity_factor: 1.0, savings_rate: 0.4, boldness: 1.0, openness: 0.5 };

    /// In the order of [`crate::evolve::TRAIT_NAMES`].
    pub fn to_array(self) -> [f32; 6] {
        [self.savings_rate, self.efficiency, self.capacity_factor, self.rent_tolerance, self.boldness, self.openness]
    }

    pub fn from_array([savings_rate, efficiency, capacity_factor, rent_tolerance, boldness, openness]: [f32; 6]) -> Traits {
        Traits { rent_tolerance, efficiency, capacity_factor, savings_rate, boldness, openness }
    }

    pub fn clamped(self) -> Traits {
        let mut t = self.to_array();
        for (x, (lo, hi)) in t.iter_mut().zip(crate::evolve::TRAIT_RANGE) {
            *x = x.clamp(lo, hi);
        }
        Traits::from_array(t)
    }
}

/// Traits for a new business, and its place in the family tree if it has a parent.
pub(crate) type Founder = (Traits, Option<Lineage>);

/// How close a business is to going under.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Health {
    #[default]
    Sound,
    /// Losing money, with savings to fall back on.
    Slipping,
    Struggling,
    /// Days from missing a bill.
    Failing,
}

impl Health {
    pub fn name(self) -> &'static str {
        match self {
            Health::Sound => "Sound",
            Health::Slipping => "Slipping",
            Health::Struggling => "Struggling",
            Health::Failing => "Failing",
        }
    }
}

/// Dense SoA storage for active businesses (length == active count).
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct BusinessSoA {
    pub suite_idx: Vec<u32>,
    pub sector: Vec<Sector>,
    pub cash_reserve: Vec<Money>,
    pub headcount: Vec<u16>,
    /// Days since the business took its first lease. Rent days count from here.
    pub lease_days: Vec<u32>,
    pub lease: Vec<Lease>,
    /// Days of fit-out left before the doors open. Zero once trading.
    pub opens_in: Vec<u16>,
    /// Days of trading.
    pub days_open: Vec<u32>,

    pub rent_tolerance: Vec<f32>,
    pub efficiency: Vec<f32>,
    pub capacity_factor: Vec<f32>,
    pub savings_rate: Vec<f32>,
    pub boldness: Vec<f32>,
    pub openness: Vec<f32>,
    pub lineage: Vec<Lineage>,

    /// Stock on hand, at cost. The money has already gone to the wholesaler.
    pub inventory: Vec<Money>,
    /// Wages earned but not yet paid, and rent run up but not yet billed.
    pub payroll_due: Vec<Money>,
    pub rent_due: Vec<Money>,
    /// Fixed costs per day: wages, rent and overhead.
    pub burn: Vec<Money>,

    /// Stable identity: survives `swap_remove` compaction, keys the PRNG.
    pub uid: Vec<u64>,
    /// How well this firm's own B2B needs were met last tick, in `[0, 1]`.
    pub input_fill: Vec<f32>,
    /// Sales the staff could handle today, after travel, opening up and so on.
    pub labour: Vec<f32>,
    /// Sales the firm can actually deliver today: `labour`, or less if stock is short.
    pub supply: Vec<f32>,
    /// Customers who came in person.
    pub visitors: Vec<f32>,
    /// Demand share won this tick divided by capacity. Above 1 the firm is turning customers away.
    pub load_factor: Vec<f32>,
    pub last_revenue: Vec<Money>,
    /// Profit on an accrual basis: rent and wages count on the day they are run up.
    pub last_profit: Vec<Money>,
    /// Running average of `last_profit` in credits (about ten days).
    pub profit_avg: Vec<f32>,
}

impl BusinessSoA {
    #[inline]
    pub fn len(&self) -> usize {
        self.suite_idx.len()
    }

    pub fn is_empty(&self) -> bool {
        self.suite_idx.is_empty()
    }

    pub fn push(&mut self, suite: u32, sector: Sector, cash: Money, headcount: u16, traits: Traits, uid: u64) -> BusinessId {
        let id = self.len() as BusinessId;
        self.suite_idx.push(suite);
        self.sector.push(sector);
        self.cash_reserve.push(cash);
        self.headcount.push(headcount);
        self.lease_days.push(0);
        self.lease.push(Lease::default());
        self.opens_in.push(0);
        self.days_open.push(0);
        self.rent_tolerance.push(traits.rent_tolerance);
        self.efficiency.push(traits.efficiency);
        self.capacity_factor.push(traits.capacity_factor);
        self.savings_rate.push(traits.savings_rate);
        self.boldness.push(traits.boldness);
        self.openness.push(traits.openness);
        self.lineage.push(Lineage { family: uid, ..Lineage::default() });
        self.inventory.push(0);
        self.payroll_due.push(0);
        self.rent_due.push(0);
        self.burn.push(0);
        self.uid.push(uid);
        self.input_fill.push(1.0);
        self.labour.push(0.0);
        self.supply.push(0.0);
        self.visitors.push(0.0);
        self.load_factor.push(0.0);
        self.last_revenue.push(0);
        self.last_profit.push(0);
        self.profit_avg.push(0.0);
        id
    }

    /// Remove row `i` in O(1) by moving the last row into its place.
    /// Returns the suite of the row that moved into slot `i`, if any.
    pub fn swap_remove(&mut self, i: usize) -> Option<u32> {
        self.suite_idx.swap_remove(i);
        self.sector.swap_remove(i);
        self.cash_reserve.swap_remove(i);
        self.headcount.swap_remove(i);
        self.lease_days.swap_remove(i);
        self.lease.swap_remove(i);
        self.opens_in.swap_remove(i);
        self.days_open.swap_remove(i);
        self.rent_tolerance.swap_remove(i);
        self.efficiency.swap_remove(i);
        self.capacity_factor.swap_remove(i);
        self.savings_rate.swap_remove(i);
        self.boldness.swap_remove(i);
        self.openness.swap_remove(i);
        self.lineage.swap_remove(i);
        self.inventory.swap_remove(i);
        self.payroll_due.swap_remove(i);
        self.rent_due.swap_remove(i);
        self.burn.swap_remove(i);
        self.uid.swap_remove(i);
        self.input_fill.swap_remove(i);
        self.labour.swap_remove(i);
        self.supply.swap_remove(i);
        self.visitors.swap_remove(i);
        self.load_factor.swap_remove(i);
        self.last_revenue.swap_remove(i);
        self.last_profit.swap_remove(i);
        self.profit_avg.swap_remove(i);
        self.suite_idx.get(i).copied()
    }

    pub fn traits(&self, i: usize) -> Traits {
        Traits {
            rent_tolerance: self.rent_tolerance[i],
            efficiency: self.efficiency[i],
            capacity_factor: self.capacity_factor[i],
            savings_rate: self.savings_rate[i],
            boldness: self.boldness[i],
            openness: self.openness[i],
        }
    }

    pub fn set_traits(&mut self, i: usize, t: Traits) {
        let t = t.clamped();
        self.rent_tolerance[i] = t.rent_tolerance;
        self.efficiency[i] = t.efficiency;
        self.capacity_factor[i] = t.capacity_factor;
        self.savings_rate[i] = t.savings_rate;
        self.boldness[i] = t.boldness;
        self.openness[i] = t.openness;
    }

    pub fn is_trading(&self, i: usize) -> bool {
        self.opens_in[i] == 0
    }

    /// Days the firm could keep paying its fixed costs with no sales at all, after
    /// setting aside the wages and rent it already owes.
    pub fn runway_days(&self, i: usize) -> f32 {
        let free = self.cash_reserve[i] - self.payroll_due[i] - self.rent_due[i];
        free as f32 / self.burn[i].max(1) as f32
    }
}

/// Every account money can sit in. `external_*` count what crossed the city boundary.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    /// The player's bank account.
    pub player: Money,
    /// What the player owes the bank. The bank is outside the city, so this is not money in it.
    pub loan: Money,
    /// The city's other landlords.
    pub landlord: Money,
    pub vc_pool: Money,
    pub households: Money,
    /// Tenants' deposits, held apart from everyone's cash.
    pub deposits: Money,
    /// Sub-cent remainders of each sector's sales pool, carried to the next tick.
    pub clearing: [Money; NS],
    pub external_in: Money,
    pub external_out: Money,
    /// `E_total(0)`.
    pub baseline: Money,
}

impl Ledger {
    pub fn internal_total(&self, firm_cash: Money) -> Money {
        firm_cash + self.player + self.landlord + self.vc_pool + self.households + self.deposits + self.clearing.iter().sum::<Money>()
    }

    /// `E_total(t) - E_total(0) - (inflow - outflow)`; zero when no money was created or lost.
    pub fn imbalance(&self, firm_cash: Money) -> Money {
        self.internal_total(firm_cash) - self.baseline - (self.external_in - self.external_out)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionError {
    OutOfBounds,
    AlreadyBuilt,
    NoSupport,
    NotBuilt,
    Occupied,
    Vacant,
    NotYours,
    AlreadyYours,
    UnderWorks,
    NoNeighbour,
    TooBig,
    NothingToDo,
    /// The applicant or tenant is not there any more.
    Gone,
    CannotAfford,
    Insufficient { need: Money, have: Money, account: &'static str },
}

impl std::fmt::Display for ActionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ActionError::OutOfBounds => write!(f, "outside the city grid"),
            ActionError::AlreadyBuilt => write!(f, "already built"),
            ActionError::NoSupport => write!(f, "nothing underneath to build on"),
            ActionError::NotBuilt => write!(f, "suite is not built"),
            ActionError::Occupied => write!(f, "suite is occupied"),
            ActionError::Vacant => write!(f, "suite is vacant"),
            ActionError::NotYours => write!(f, "this space is not yours"),
            ActionError::AlreadyYours => write!(f, "this is already yours"),
            ActionError::UnderWorks => write!(f, "the builders are still in"),
            ActionError::NoNeighbour => write!(f, "there is no office on its right"),
            ActionError::TooBig => write!(f, "the office would be too large"),
            ActionError::NothingToDo => write!(f, "nothing to change"),
            ActionError::Gone => write!(f, "they have already gone"),
            ActionError::CannotAfford => write!(f, "they could not raise the money to move"),
            ActionError::Insufficient { need, have, account } => {
                write!(f, "{account} has {:.0}, needs {:.0}", credits(*have), credits(*need))
            }
        }
    }
}

/// Persistent physical building grid + continuous utility/market fields.
#[derive(Serialize, Deserialize)]
pub struct TowerWorld {
    #[serde(deserialize_with = "crate::site::saved::config")]
    pub cfg: SimConfig,
    pub num_towers: usize,
    pub floors: usize,
    pub suites_per_floor: usize,

    // Built structure (persists across business birth/collapse cycles).
    pub suite_built: Vec<bool>,
    pub grid: Vec<BusinessId>,
    /// `suite_built` as 0.0 / 1.0 for the stencil.
    pub(crate) built_mask: Vec<f32>,
    pub floor_built: Vec<u16>,
    pub floor_occupied: Vec<u16>,
    pub tower_built: Vec<u32>,
    pub tower_cars: Vec<u32>,
    /// Employees who work above the lobby.
    pub tower_commuters: Vec<u32>,
    pub elevators: Vec<ElevatorState>,
    /// Travel times and willingness to travel, per tower.
    pub travel: Vec<TravelKernel>,
    /// Remote-client market per tower and sector: demand, prestige-weighted capacity
    /// competing for it, and the demand share each unit of that capacity wins.
    pub remote_demand: Vec<[f32; NS]>,
    pub remote_reach: Vec<[f32; NS]>,
    pub remote_capture: Vec<[f32; NS]>,
    pub remote_planned: Vec<[f32; NS]>,

    // Continuous fields. Per suite:
    pub foot_traffic: Vec<f32>,
    pub stigma: Vec<f32>,
    // Per floor (`tower * floors + floor`):
    /// The tower's elevator load, zero in the lobby.
    pub elevator_load: Vec<f32>,
    pub floor_rent: Vec<f32>,
    // Per suite and sector, flattened `[suite_idx * NUM_SECTORS + sector]`:
    /// Demand raised at each suite.
    pub demand_raw: Vec<f32>,
    /// Deposit buffer: capacity, then (after rationing) the part of it actually sold.
    pub supply_raw: Vec<f32>,
    /// `W * D`: demand within reach of each suite, weighted by willingness to travel.
    pub sector_demand: Vec<f32>,
    /// `W * C`: open capacity within reach of each suite.
    pub sector_supply: Vec<f32>,
    /// `W *` capacity that is on its way: leases signed but not open, and firms still
    /// building a clientele. Founders look at this so they do not all chase one gap.
    pub planned_supply: Vec<f32>,
    /// Reachable rationing ratio: local demand a unit of capacity placed here would win.
    pub capture: Vec<f32>,
    /// Fraction of the demand raised at this suite that got served.
    pub fill: Vec<f32>,
    pub scratch: Vec<f32>,

    pub property: Property,
    /// Who wants the player's vacant offices, and which tenants want to renew.
    pub applicants: Vec<Applicant>,
    pub renewals: Vec<Renewal>,
    /// When true, an agent picks tenants and agrees renewals for the player, for a fee.
    pub letting_agent: bool,
    /// Desks the player rents out by the day, and the bays they take up on each floor.
    pub workspaces: Vec<SharedSpace>,
    pub floor_shared: Vec<u16>,
    pub history: History,
    /// Where the economy stands today.
    pub cycle: Cycle,

    pub pop: BusinessSoA,
    pub ledger: Ledger,
    pub tick: u64,
    pub seed: u64,
    pub next_uid: u64,
    /// PRNG key of each suite (its own index by default). Every per-suite random draw
    /// is keyed on this, so a test can give mirrored towers mirrored draws.
    pub suite_key: Vec<u64>,

    /// Runtime multipliers on external demand (GUI "shock" sliders).
    pub demand_shock: [f32; NS],
    /// When true, the player builds for free (money is minted from outside).
    pub sandbox: bool,

    pub stats: TickStats,
    /// Wall-clock nanoseconds spent in each of the four phases, summed over all ticks.
    #[serde(skip)]
    pub phase_nanos: [u64; 4],
    #[serde(skip)]
    pub(crate) ws: Workspace,
}

impl TowerWorld {
    pub fn new(mut cfg: SimConfig) -> Self {
        cfg.sanitize();
        let (nt, nf, nsu) = (cfg.world.towers, cfg.world.floors, cfg.world.suites_per_floor);
        let n = nt * nf * nsu;
        let landlord = cents(cfg.finance.landlord_initial);
        let vc_pool = cents(cfg.finance.vc_initial);
        let player = cents(cfg.property.player_initial);
        let history = History::new(&cfg.macro_cycle, cfg.macro_cycle.seed.unwrap_or(cfg.world.seed));
        let cycle = history.cycle(&cfg.macro_cycle, 0);
        let mut world = TowerWorld {
            num_towers: nt,
            floors: nf,
            suites_per_floor: nsu,
            suite_built: vec![false; n],
            grid: vec![VACANT; n],
            built_mask: vec![0.0; n],
            floor_built: vec![0; nt * nf],
            floor_occupied: vec![0; nt * nf],
            tower_built: vec![0; nt],
            tower_cars: vec![cfg.elevator.initial_cars; nt],
            tower_commuters: vec![0; nt],
            elevators: vec![ElevatorState::default(); nt],
            travel: vec![TravelKernel::default(); nt],
            remote_demand: vec![[0.0; NS]; nt],
            remote_reach: vec![[0.0; NS]; nt],
            remote_capture: vec![[0.0; NS]; nt],
            remote_planned: vec![[0.0; NS]; nt],
            foot_traffic: vec![0.0; n],
            stigma: vec![0.0; n],
            elevator_load: vec![0.0; nt * nf],
            floor_rent: vec![0.0; nt * nf],
            demand_raw: vec![0.0; n * NS],
            supply_raw: vec![0.0; n * NS],
            sector_demand: vec![0.0; n * NS],
            sector_supply: vec![0.0; n * NS],
            planned_supply: vec![0.0; n * NS],
            capture: vec![0.0; n * NS],
            fill: vec![0.0; n * NS],
            scratch: vec![0.0; n * NS],
            property: Property::new(n, nt * nf),
            applicants: Vec::new(),
            renewals: Vec::new(),
            letting_agent: false,
            workspaces: Vec::new(),
            floor_shared: vec![0; nt * nf],
            history,
            cycle,
            pop: BusinessSoA::default(),
            ledger: Ledger { player, landlord, vc_pool, baseline: player + landlord + vc_pool, ..Ledger::default() },
            tick: 0,
            seed: cfg.world.seed,
            next_uid: 1,
            suite_key: (0..n as u64).collect(),
            demand_shock: [1.0; NS],
            sandbox: false,
            stats: TickStats::default(),
            phase_nanos: [0; 4],
            ws: Workspace::default(),
            cfg,
        };
        for t in 0..nt {
            let pre = world.cfg.world.initial_built_floors.clone();
            let built = if pre.is_empty() { 1 } else { pre[t % pre.len()] }.min(nf);
            let per_car = world.cfg.elevator.floors_per_car;
            if per_car > 0 {
                world.tower_cars[t] = world.tower_cars[t].max((built as u32).div_ceil(per_car));
            }
            for f in 0..built {
                let [lo, hi] = world.cfg.property.initial_condition;
                let condition = lo + (hi - lo) * rng::unit(world.seed, 0, (t * nf + f) as u64, Stream::Condition);
                for x in 0..nsu {
                    let v = world.idx(t, f, x);
                    world.property.condition[v] = condition;
                    world.mark_built(v);
                }
                world.lay_out_floor(t * nf + f);
            }
        }
        world.refresh_rent();
        world.refresh_travel();
        world.stats = TickStats::snapshot(&world);
        world
    }

    // ---- indexing -------------------------------------------------------

    #[inline]
    pub fn total_suites(&self) -> usize {
        self.grid.len()
    }

    #[inline]
    pub fn idx(&self, tower: usize, floor: usize, suite: usize) -> usize {
        (tower * self.floors + floor) * self.suites_per_floor + suite
    }

    /// `(tower, floor, suite)` of a flat suite index.
    #[inline]
    pub fn coords(&self, idx: usize) -> (usize, usize, usize) {
        let x = idx % self.suites_per_floor;
        let tf = idx / self.suites_per_floor;
        (tf / self.floors, tf % self.floors, x)
    }

    /// Index into the per-floor arrays for the floor a suite sits on.
    #[inline]
    pub fn floor_slot(&self, idx: usize) -> usize {
        idx / self.suites_per_floor
    }

    #[inline]
    pub fn business_at(&self, idx: usize) -> Option<usize> {
        match self.grid[idx] {
            VACANT => None,
            id => Some(id as usize),
        }
    }

    /// Rent per day for one bay at `idx`, with the owner's mark-up or discount.
    #[inline]
    pub fn rent_at(&self, idx: usize) -> f32 {
        let at = self.anchor_of(idx);
        self.floor_rent[self.floor_slot(idx)] * self.rent_quality(at) * self.property.ask[at]
    }

    /// Rent per day for the whole office at `idx`.
    #[inline]
    pub fn office_rent(&self, idx: usize) -> f32 {
        self.rent_at(idx) * self.bays_of(idx) as f32
    }

    pub fn date(&self) -> Date {
        Date::after(self.cfg.macro_cycle.start_year, self.tick)
    }

    pub fn built_count(&self) -> usize {
        self.tower_built.iter().map(|&b| b as usize).sum()
    }

    pub fn firm_cash_total(&self) -> Money {
        self.pop.cash_reserve.iter().sum()
    }

    // ---- configuration --------------------------------------------------

    /// Swap in new parameters without disturbing the city. Grid dimensions and
    /// the seed are fixed for the life of a world and are carried over.
    pub fn set_config(&mut self, mut cfg: SimConfig) {
        cfg.world.towers = self.num_towers;
        cfg.world.floors = self.floors;
        cfg.world.suites_per_floor = self.suites_per_floor;
        cfg.world.seed = self.seed;
        cfg.world.elevator_column = self.cfg.world.elevator_column;
        cfg.macro_cycle.start_year = self.cfg.macro_cycle.start_year;
        cfg.macro_cycle.seed = self.cfg.macro_cycle.seed;
        cfg.sanitize();
        if cfg.macro_cycle != self.cfg.macro_cycle {
            self.history = History::new(&cfg.macro_cycle, cfg.macro_cycle.seed.unwrap_or(self.seed));
        }
        self.cfg = cfg;
        self.cycle = self.history.cycle(&self.cfg.macro_cycle, self.tick);
        self.refresh_travel();
    }

    // ---- travel ---------------------------------------------------------

    /// Recount today's elevator riders and rebuild every tower's travel times.
    /// Riders are the staff above the lobby plus a share of yesterday's customers.
    pub(crate) fn refresh_travel(&mut self) {
        let (nf, nsu) = (self.floors, self.suites_per_floor);
        self.tower_commuters.fill(0);
        // Fixed point, so the total does not depend on the order firms are visited in.
        let mut visitors = vec![0i64; self.num_towers];
        for i in 0..self.pop.len() {
            let slot = self.pop.suite_idx[i] as usize / nsu;
            if slot % nf != 0 {
                self.tower_commuters[slot / nf] += self.pop.headcount[i] as u32;
                visitors[slot / nf] += (self.pop.visitors[i] as f64 * 1024.0).round() as i64;
            }
        }
        for w in &self.workspaces {
            let slot = w.office as usize / nsu;
            if slot % nf != 0 {
                self.tower_commuters[slot / nf] += w.guests as u32;
            }
        }
        for t in 0..self.num_towers {
            let floors = (0..nf).rev().find(|f| self.floor_built[t * nf + f] > 0).map_or(1, |f| f + 1);
            let guests = (visitors[t] as f64 / 1024.0) as f32;
            let riders = self.tower_commuters[t] as f32 + self.cfg.elevator.visitor_rush_share * guests;
            let state = ElevatorState::compute(&self.cfg.travel, &self.cfg.elevator, floors - 1, self.tower_cars[t], riders);
            self.travel[t].rebuild(&self.cfg, &state, floors, nsu);
            for f in 0..nf {
                self.elevator_load[t * nf + f] = if f == 0 { 0.0 } else { state.load };
            }
            self.elevators[t] = state;
        }
    }

    /// Minutes from the street door to a suite, by foot and by the quicker of stairs
    /// and elevator.
    pub fn minutes_from_street(&self, idx: usize) -> f32 {
        let (t, f, x) = self.coords(idx);
        self.travel[t].from_street(f, x)
    }

    /// Share of the paid day a sector's staff at `idx` spend serving customers, once
    /// getting to the suite and opening up are taken out.
    pub fn productive_share(&self, idx: usize, sector: usize) -> f32 {
        let t = &self.cfg.travel;
        let lost = t.staff_trips * self.minutes_from_street(idx) + self.cfg.sectors.setup_minutes[sector];
        (1.0 - lost / t.workday_minutes).max(0.05)
    }

    /// How a business is doing, judged by its savings and its recent results.
    pub fn health(&self, i: usize) -> Health {
        let p = &self.pop;
        if !p.is_trading(i) {
            return Health::Sound;
        }
        let (runway, losing) = (p.runway_days(i), p.profit_avg[i] < 0.0);
        if runway < 5.0 {
            Health::Failing
        } else if runway < 12.0 || (runway < 22.0 && losing) {
            Health::Struggling
        } else if runway < 45.0 && losing {
            Health::Slipping
        } else {
            Health::Sound
        }
    }

    /// Give a city a past: let it fill up in normal times, then start the calendar. The
    /// player joins a going concern rather than empty towers.
    pub fn settled(cfg: SimConfig, days: u64) -> Self {
        Self::settled_by(cfg, days, 0)
    }

    /// The same, for a player who arrives on day `day` of the calendar: the city has also
    /// lived through the last few years of the real economy.
    pub fn settled_by(cfg: SimConfig, days: u64, day: u64) -> Self {
        let mut world = TowerWorld::new(cfg);
        let history = world.cfg.macro_cycle.clone();
        world.cfg.macro_cycle.source = crate::config::CycleSource::Wave;
        world.cfg.macro_cycle.amplitude = 0.0;
        world.run(days);
        world.cfg.macro_cycle = history;
        let lead = days.min(day);
        world.tick = day - lead;
        for line in &mut world.pop.lineage {
            if let Some(last) = &mut line.last {
                last.day = (last.day + world.tick).saturating_sub(days);
            }
        }
        world.cycle = world.history.cycle(&world.cfg.macro_cycle, world.tick);
        world.run(lead);
        world.phase_nanos = [0; 4];
        world.ws = Workspace::default();
        world.stats = TickStats::snapshot(&world);
        world
    }

    /// Give the player a different sum to start with. Only for a city they are new to: the
    /// books start over from here.
    pub fn set_player_cash(&mut self, cash: Money) {
        self.ledger.baseline += cash - self.ledger.player;
        self.ledger.player = cash;
        self.stats = TickStats::snapshot(self);
    }

    /// Money the player brings into the city, or takes out of it if negative.
    pub fn wire(&mut self, amount: Money) {
        self.ledger.player += amount;
        self.ledger.external_in += amount.max(0);
        self.ledger.external_out += (-amount).max(0);
    }

    // ---- structure ------------------------------------------------------

    /// Knock some of a starting floor's bays together, so the city offers a mix of sizes.
    fn lay_out_floor(&mut self, slot: usize) {
        let from = slot * self.suites_per_floor;
        let mut x = 0;
        while x < self.suites_per_floor {
            let at = from + x;
            let u = rng::unit(self.seed, 1, at as u64, Stream::Condition);
            let share = self.cfg.property.larger_offices;
            let bays = if u < 0.12 * share { 3 } else if u < 0.45 * share { 2 } else { 1 };
            let bays = bays.min(self.cfg.property.max_bays as usize).min(self.suites_per_floor - x);
            for v in at..at + bays {
                self.property.anchor[v] = at as u32;
                self.property.bays[v] = if v == at { bays as u8 } else { 0 };
            }
            x += bays;
        }
    }

    fn mark_built(&mut self, idx: usize) {
        if !self.suite_built[idx] {
            self.suite_built[idx] = true;
            self.built_mask[idx] = 1.0;
            self.floor_built[idx / self.suites_per_floor] += 1;
            self.tower_built[idx / (self.suites_per_floor * self.floors)] += 1;
        }
    }

    /// Cost of constructing one suite; higher floors cost more to reach.
    pub fn build_cost(&self, idx: usize) -> Money {
        let (_, f, _) = self.coords(idx);
        cents(self.cfg.finance.build_cost_per_suite * (1.0 + 0.02 * f as f64))
    }

    pub fn can_build(&self, idx: usize) -> Result<(), ActionError> {
        if idx >= self.total_suites() {
            return Err(ActionError::OutOfBounds);
        }
        if self.suite_built[idx] {
            return Err(ActionError::AlreadyBuilt);
        }
        let (_, f, _) = self.coords(idx);
        if f > 0 && !self.suite_built[idx - self.suites_per_floor] {
            return Err(ActionError::NoSupport);
        }
        // A floor belongs to whoever starts it.
        if self.floor_built[self.floor_slot(idx)] > 0 && !self.is_mine(idx) && !self.sandbox {
            return Err(ActionError::NotYours);
        }
        Ok(())
    }

    /// Player action: construct a suite. Starting a floor makes it the player's. Paid from
    /// their account, or from outside in sandbox mode. Built space is permanent.
    pub fn build_suite(&mut self, idx: usize) -> Result<(), ActionError> {
        self.can_build(idx)?;
        let cost = self.build_cost(idx);
        self.player_spend(cost)?;
        let slot = self.floor_slot(idx);
        if self.floor_built[slot] == 0 {
            self.property.floor_owner[slot] = Owner::Player;
        }
        self.property.condition[idx] = 1.0;
        self.property.works[idx] = if self.sandbox { 0 } else { self.cfg.property.build_days };
        self.mark_built(idx);
        self.refresh_rent();
        self.refresh_travel();
        Ok(())
    }

    /// Player action: build every buildable suite on a floor. Returns how many were built.
    pub fn build_floor(&mut self, tower: usize, floor: usize) -> Result<usize, ActionError> {
        if tower >= self.num_towers || floor >= self.floors {
            return Err(ActionError::OutOfBounds);
        }
        let mut built = 0;
        let mut last_err = ActionError::AlreadyBuilt;
        for x in 0..self.suites_per_floor {
            match self.build_suite(self.idx(tower, floor, x)) {
                Ok(()) => built += 1,
                Err(e @ ActionError::Insufficient { .. }) => {
                    last_err = e;
                    break;
                }
                Err(e) => {
                    if last_err == ActionError::AlreadyBuilt {
                        last_err = e;
                    }
                }
            }
        }
        if built > 0 { Ok(built) } else { Err(last_err) }
    }

    /// Player action: add an elevator car to a tower the player has a stake in.
    pub fn add_elevator_car(&mut self, tower: usize) -> Result<(), ActionError> {
        if tower >= self.num_towers {
            return Err(ActionError::OutOfBounds);
        }
        let stake = (0..self.floors).any(|f| self.property.floor_owner[tower * self.floors + f] == Owner::Player);
        if !stake && !self.sandbox {
            return Err(ActionError::NotYours);
        }
        self.player_spend(cents(self.cfg.elevator.car_cost as f64))?;
        self.tower_cars[tower] += 1;
        self.refresh_travel();
        Ok(())
    }

    // ---- tenants --------------------------------------------------------

    /// Player action: place a hand-picked tenant, funded like any startup from
    /// the venture pool (or from outside money in sandbox mode).
    pub fn seed_business(&mut self, idx: usize, sector: Sector) -> Result<BusinessId, ActionError> {
        if idx >= self.total_suites() {
            return Err(ActionError::OutOfBounds);
        }
        if !self.suite_built[idx] {
            return Err(ActionError::NotBuilt);
        }
        let idx = self.anchor_of(idx);
        if self.grid[idx] != VACANT {
            return Err(ActionError::Occupied);
        }
        if self.property.works[idx] > 0 {
            return Err(ActionError::UnderWorks);
        }
        if self.is_shared(idx) {
            return Err(ActionError::Occupied);
        }
        let terms = self.standard_terms(idx, sector.idx());
        let seed_capital = self.founding_capital(idx, sector.idx());
        if self.ledger.vc_pool < seed_capital {
            if !self.sandbox {
                return Err(ActionError::Insufficient { need: seed_capital, have: self.ledger.vc_pool, account: "Venture pool" });
            }
            let top_up = seed_capital - self.ledger.vc_pool;
            self.ledger.vc_pool += top_up;
            self.ledger.external_in += top_up;
        }
        self.ledger.vc_pool -= seed_capital;
        let id = self.spawn(idx, sector, seed_capital, (Traits::BASELINE, None), terms, None);
        self.applicants.retain(|a| a.office as usize != idx);
        self.refresh_rent();
        Ok(id)
    }

    /// What it takes to get the tenant at `idx` to give up their lease today.
    pub fn eviction_cost(&self, idx: usize) -> Money {
        let fee = self.business_at(idx).map_or(0, |i| self.break_fee(i));
        cents(self.cfg.firm.moving_cost as f64) + fee
    }

    /// Player action: buy a tenant out. They pay its move and, while the lease has time to
    /// run, the same fee it would have paid for leaving. It settles the wages and rent it
    /// owes as far as its cash goes, and whatever is left returns to the venture pool.
    pub fn evict(&mut self, idx: usize) -> Result<(), ActionError> {
        if idx >= self.total_suites() {
            return Err(ActionError::OutOfBounds);
        }
        let Some(i) = self.business_at(idx) else {
            return Err(ActionError::Vacant);
        };
        if !self.sandbox {
            if !self.controls(idx) {
                return Err(ActionError::NotYours);
            }
            let compensation = self.eviction_cost(idx);
            self.need_cash(compensation)?;
            self.ledger.player -= compensation;
            self.pop.cash_reserve[i] += compensation;
        }
        self.move_out(i);
        self.refresh_rent();
        Ok(())
    }

    /// Sign a lease. The fit-out and the opening stock are bought from the seed capital
    /// straight away; staff start on opening day.
    pub(crate) fn spawn(&mut self, idx: usize, sector: Sector, cash: Money, (traits, parent): Founder, terms: Terms, uid: Option<u64>) -> BusinessId {
        debug_assert!(self.suite_built[idx] && self.grid[idx] == VACANT);
        let uid = uid.unwrap_or_else(|| {
            self.next_uid += 1;
            self.next_uid - 1
        });
        let a = sector.idx();
        let deposit = self.deposit(&terms).min(cash);
        let (fitout, stock) = self.setup_costs(idx, sector);
        let fitout = fitout.min(cash - deposit);
        let stock = stock.min(cash - deposit - fitout);
        let staff = self.cfg.sectors.startup_headcount[a] * self.bays_of(idx) as u16;
        let fitout_days = (self.cfg.sectors.fitout_days[a] as f32 * self.fitout_left(idx, sector)).ceil() as u16;
        let headcount = if fitout_days == 0 { staff } else { 0 };
        self.ledger.external_out += fitout + stock;
        let id = self.pop.push(idx as u32, sector, cash - fitout - stock, headcount, traits.clamped(), uid);
        self.pop.inventory[id as usize] = stock;
        if let Some(line) = parent {
            self.pop.lineage[id as usize] = line;
        }
        self.pop.opens_in[id as usize] = fitout_days;
        self.sign(id as usize, terms);
        self.occupy(idx, id);
        id
    }

    /// Share of a tenant's own fit-out still to do: space already fitted out for the trade
    /// saves most of the work.
    pub(crate) fn fitout_left(&self, idx: usize, sector: Sector) -> f32 {
        if self.property.fit[idx] == Fit::For(sector) { 1.0 - self.cfg.property.fit_saving } else { 1.0 }
    }

    /// What a new business spends before opening: `(fit-out, opening stock)`.
    pub(crate) fn setup_costs(&self, idx: usize, sector: Sector) -> (Money, Money) {
        let (a, s) = (sector.idx(), &self.cfg.sectors);
        let bays = self.bays_of(idx);
        let fitout = cents((s.fitout_cost[a] * self.fitout_left(idx, sector)) as f64 * bays as f64);
        let first_sales = (s.startup_headcount[a] * bays as u16) as f32 * s.output_per_head[a] * self.cfg.firm.brand_initial;
        (fitout, cents((first_sales * s.cogs_share[a] * s.stock_days[a]) as f64))
    }

    /// Mark every bay of the office at `anchor` as let to `id`.
    pub(crate) fn occupy(&mut self, anchor: usize, id: BusinessId) {
        let bays = self.bays_of(anchor);
        self.grid[anchor..anchor + bays].fill(id);
        self.floor_occupied[anchor / self.suites_per_floor] += bays as u16;
    }

    pub(crate) fn vacate(&mut self, anchor: usize) {
        let bays = self.bays_of(anchor);
        self.grid[anchor..anchor + bays].fill(VACANT);
        self.floor_occupied[anchor / self.suites_per_floor] -= bays as u16;
    }

    /// Credit rent to whoever lets the office.
    pub(crate) fn pay_owner(&mut self, idx: usize, rent: Money) {
        *self.owner_account(idx) += rent;
    }

    pub(crate) fn owner_account(&mut self, idx: usize) -> &mut Money {
        if self.controls(idx) { &mut self.ledger.player } else { &mut self.ledger.landlord }
    }

    /// Seed capital for a startup: a firm that opens in a bigger office needs more.
    pub fn seed_money(&self, sector: usize, bays: usize) -> Money {
        cents(self.cfg.sectors.seed_capital[sector] as f64 * bays as f64)
    }

    /// What investors put into a startup on standard terms: its seed money and the deposit.
    pub fn founding_capital(&self, idx: usize, sector: usize) -> Money {
        self.seed_money(sector, self.bays_of(idx)) + self.deposit(&self.standard_terms(idx, sector))
    }

    /// Phase-4 compaction step: O(1) removal that keeps `grid` and `pop` in bijection.
    pub(crate) fn remove_business(&mut self, i: usize) {
        let (suite, uid) = (self.pop.suite_idx[i] as usize, self.pop.uid[i]);
        self.renewals.retain(|r| r.uid != uid);
        self.applicants.retain(|a| a.uid != uid);
        self.vacate(suite);
        if let Some(moved_suite) = self.pop.swap_remove(i) {
            let at = moved_suite as usize;
            let bays = self.bays_of(at);
            self.grid[at..at + bays].fill(i as BusinessId);
        }
    }

    /// Traits for a founder at `idx`: copied from the best-capitalised firm of the
    /// same sector nearby (a spin-off), otherwise the sector baseline, then mutated.
    pub(crate) fn founder_traits(&self, idx: usize, sector: Sector) -> Founder {
        let (t, f, x) = self.coords(idx);
        let mut parent: Option<(Money, usize, usize)> = None; // (cash, distance, pop index)
        for df in -1isize..=1 {
            let ff = f as isize + df;
            if ff < 0 || ff >= self.floors as isize {
                continue;
            }
            for dx in -3isize..=3 {
                let xx = x as isize + dx;
                if xx < 0 || xx >= self.suites_per_floor as isize {
                    continue;
                }
                let j = self.idx(t, ff as usize, xx as usize);
                if let Some(i) = self.business_at(j) {
                    if self.pop.sector[i] != sector {
                        continue;
                    }
                    let cand = (self.pop.cash_reserve[i], (df.abs() * 4 + dx.abs()) as usize, i);
                    let better = match parent {
                        None => true,
                        Some(p) => (cand.0, std::cmp::Reverse(cand.1), std::cmp::Reverse(self.pop.uid[i]))
                            > (p.0, std::cmp::Reverse(p.1), std::cmp::Reverse(self.pop.uid[p.2])),
                    };
                    if better {
                        parent = Some(cand);
                    }
                }
            }
        }
        let base = parent.map(|p| self.pop.traits(p.2)).unwrap_or(Traits::BASELINE);
        let line = parent.map(|p| {
            let theirs = self.pop.lineage[p.2];
            Lineage { parent: Some(self.pop.uid[p.2]), family: theirs.family, generation: theirs.generation + 1, ..Lineage::default() }
        });
        let sigma = self.cfg.birth.mutation as f64;
        if sigma == 0.0 {
            return (base.clamped(), line);
        }
        let key = self.suite_key[idx];
        let g = |k: u64| (sigma * rng::gauss(self.seed, self.tick, key, Stream::Mutate as u64 + 16 * k)).exp() as f32;
        let traits = Traits {
            rent_tolerance: base.rent_tolerance * g(0),
            efficiency: base.efficiency * g(1),
            capacity_factor: base.capacity_factor * g(2),
            // Thrift is a matter of temperament: it varies far more than the rest.
            savings_rate: base.savings_rate * g(3).powi(6),
            boldness: base.boldness * g(4).powi(3),
            openness: base.openness * g(5).powi(3),
        };
        (traits.clamped(), line)
    }

    // ---- rent -----------------------------------------------------------

    /// `Rent(y, rho) = R_base * (1 + beta * y) * (1 + gamma * rho^p)` for every floor,
    /// with a frontage premium on floor 0.
    pub(crate) fn refresh_rent(&mut self) {
        let r = &self.cfg.rent;
        for slot in 0..self.floor_rent.len() {
            let floor = slot % self.floors;
            let built = self.floor_built[slot];
            let rho = if built > 0 { (self.floor_occupied[slot] + self.floor_shared[slot]) as f32 / built as f32 } else { 0.0 };
            let frontage = if floor == 0 { 1.0 + r.lobby_premium } else { 1.0 };
            self.floor_rent[slot] =
                r.base * frontage * (1.0 + r.height_premium * floor as f32) * (1.0 + r.scarcity * rho.powf(r.exponent));
        }
    }

    /// Brand maturity multiplier on effective capacity.
    #[inline]
    pub fn brand(&self, days_open: u32) -> f32 {
        let f = &self.cfg.firm;
        let t = (days_open as f32 / f.brand_days as f32).min(1.0);
        f.brand_initial + (1.0 - f.brand_initial) * t
    }

    /// Remote-client premium for a firm of `sector` on `floor`.
    #[inline]
    pub fn prestige(&self, sector: usize, floor: usize) -> f32 {
        1.0 + self.cfg.sectors.height_prestige[sector] * floor as f32 / (self.floors - 1).max(1) as f32
    }

    /// Outside demand relative to normal, for the economy as a whole.
    pub fn macro_multiplier(&self) -> f32 {
        self.cycle.economy
    }
}
