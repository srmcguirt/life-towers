//! Data-driven calibration. Everything that shapes the ecosystem lives here so it
//! can be tuned from TOML (or the GUI sliders) without recompiling.

use serde::{Deserialize, Serialize};

pub const NUM_SECTORS: usize = 8;
pub const NS: usize = NUM_SECTORS;

/// The calibration shipped with the binary.
pub const DEFAULT_TOML: &str = include_str!("../config/default.toml");

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimConfig {
    pub world: WorldCfg,
    pub travel: TravelCfg,
    pub rent: RentCfg,
    pub market: MarketCfg,
    pub birth: BirthCfg,
    pub evolution: EvolutionCfg,
    pub firm: FirmCfg,
    pub elevator: ElevatorCfg,
    pub macro_cycle: MacroCfg,
    pub finance: FinanceCfg,
    pub property: PropertyCfg,
    pub lease: LeaseCfg,
    pub workspace: WorkspaceCfg,
    pub sectors: SectorTable,
    pub needs: NeedsCfg,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldCfg {
    pub towers: usize,
    pub floors: usize,
    pub suites_per_floor: usize,
    pub seed: u64,
    pub initial_built_floors: Vec<usize>,
    /// Column of the elevator core. Defaults to the middle of the floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevator_column: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TravelCfg {
    /// Minutes to walk past one suite.
    pub walk_minutes_per_suite: f32,
    pub stairs_minutes_per_floor: f32,
    /// Elevator speed: minutes per floor once moving.
    pub ride_minutes_per_floor: f32,
    /// Doors opening, people getting on and off, doors closing.
    pub stop_minutes: f32,
    /// Paid minutes in a working day.
    pub workday_minutes: f32,
    /// Trips between the street and the suite each employee makes per day.
    pub staff_trips: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RentCfg {
    pub base: f32,
    /// Extra rent for street frontage on floor 0.
    pub lobby_premium: f32,
    pub height_premium: f32,
    pub scarcity: f32,
    pub exponent: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketCfg {
    pub epsilon_unserved: f32,
    pub input_dependency: f32,
    pub noise: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BirthCfg {
    /// Chance per day that an eligible vacant suite gets a founder.
    pub founding_rate: f32,
    pub min_margin: f32,
    /// Nobody opens without a plan that gets through the first year. This is the cash it
    /// must leave at the worst point, in days of fixed costs ...
    pub first_year_cushion: f32,
    /// Founders allow for between this much of that cushion and one more whole one.
    pub least_prudence: f32,
    /// The plan must work with this share less trade than expected.
    pub stress: f32,
    /// ... and the most investors will put in to get there, as a multiple of the usual seed
    /// money. A cushion of -10000 switches the check off.
    pub max_backing: f32,
    pub max_elevator_load: f32,
    pub stigma_decay: f32,
    pub stigma_penalty: f32,
    pub mutation: f32,
}

/// How businesses change during their lives (see `evolve`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvolutionCfg {
    /// Chance per month that a business of average openness, under full stress, changes. 0 turns learning off.
    pub learning: f32,
    /// How far a business moves towards the neighbour it copies, and how imperfectly.
    pub copy_share: f32,
    pub copy_error: f32,
    /// What changing costs, in days of fixed costs.
    pub cost_days: f32,
    /// How long a change is tried out before it is kept or undone.
    pub trial_days: u32,
    /// Chance of change for a sound business, relative to one in trouble.
    pub curiosity: f32,
    /// How much a neighbour's savings count towards looking successful, next to its profit.
    pub respect_for_savings: f32,
    /// How much harder surprise bills hit lean firms: they grow with leanness to this power.
    pub brittleness: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirmCfg {
    pub suite_max_heads: u16,
    pub hire_utilization: f32,
    pub fire_utilization: f32,
    /// Fraction of headcount hired or laid off per payday.
    pub growth_step: f32,
    pub brand_initial: f32,
    pub brand_days: u32,
    /// Days between paydays. Wages build up as a debt in between.
    pub payday_every: u32,
    /// Days between rent bills, counted from the day the lease was signed.
    pub rent_every: u32,
    /// Runway an owner saves towards; cash beyond it is paid out to investors.
    /// How long a new owner puts the business's cushion before their own pay and new staff.
    pub careful_days: u32,
    pub reserve_days: f32,
    /// Runway a firm must hold before it hires.
    pub hire_reserve_days: f32,
    /// Chance per day of an unexpected bill (a breakdown, a lawsuit, a flood) ...
    pub shock_chance: f32,
    /// ... and its typical size, in days of fixed costs.
    pub shock_days: f32,
    pub relocation: bool,
    pub relocate_min_age: u32,
    pub relocate_candidates: u32,
    pub moving_cost: f32,
    pub relocate_payback_days: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElevatorCfg {
    pub initial_cars: u32,
    /// Towers taller than that start with one car per this many floors. 0 turns this off.
    pub floors_per_car: u32,
    pub car_cost: f32,
    pub persons_per_car: f32,
    /// Length of the morning rush everyone tries to ride in.
    pub rush_minutes: f32,
    /// Stops a car makes on one round trip in the rush.
    pub stops_per_trip: f32,
    /// How sharply waits grow once the bank fills up: `1 + crowding * load^2`.
    pub crowding: f32,
    /// Share of a day's customers who ride during the rush.
    pub visitor_rush_share: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MacroCfg {
    pub source: CycleSource,
    /// The city is founded on 1 January of this year. The data covers 1990 to 2024 and then repeats.
    pub start_year: i32,
    /// Seed for the reshuffling, when it is not the city's own: places in one country share
    /// one economy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// How far the seed reshuffles history: 0 replays it exactly, 1 deals the real cycles
    /// out in a new order, length and strength.
    pub remix: f32,
    /// How many times harder outside demand swings than employment did, per sector ...
    pub sensitivity: [f32; NS],
    /// ... and for the economy as a whole, which sets how much venture money flows.
    pub economy_sensitivity: f32,
    /// How much of each industry's long-run growth reaches the city: 0 none, 1 all of it.
    pub growth: f32,
    /// Stiffness of the trend line. Higher leaves longer swings in the cycle.
    pub trend_smoothing: f64,
    /// Only used when `source = "wave"`.
    pub amplitude: f32,
    pub period: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CycleSource {
    /// US employment by industry since 1990 (see `history`).
    History,
    /// A plain sine wave, the same for every sector.
    Wave,
}

/// Property prices, building work and lending. Costs are per bay (one suite).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropertyCfg {
    pub player_initial: f64,
    /// Condition of the floors that exist at the start is drawn between these.
    pub initial_condition: [f32; 2],
    /// Share of the starting space that is already in offices of two or three bays.
    pub larger_offices: f32,
    pub max_bays: u8,
    /// Office sizes each sector is happiest in, in bays.
    pub size_min: [u8; NS],
    pub size_max: [u8; NS],
    /// Output gained in an office of the right size, and lost per bay further out.
    pub size_bonus: f32,
    pub size_penalty: f32,
    /// Output gained with the right fit-out, and lost with the wrong one.
    pub fit_bonus: f32,
    pub fit_penalty: f32,
    /// Extra rent fitted space commands.
    pub fit_rent: f32,
    /// Share of a tenant's own fit-out time and cost saved by moving into fitted space.
    pub fit_saving: f32,
    /// How strongly condition moves rent and output: +/- half of this from worst to best.
    pub condition_rent: f32,
    pub condition_output: f32,
    pub wear_per_year: f32,
    pub fit_cost: [f32; NS],
    pub fit_days: u16,
    pub strip_cost: f32,
    /// Bringing a derelict bay up to new; less when it is in better shape.
    pub renovate_cost: f32,
    pub renovate_days: u16,
    pub wall_cost: f32,
    pub wall_days: u16,
    pub build_days: u16,
    /// Yearly return property buyers ask for in normal times.
    pub cap_rate: f64,
    /// How hard prices react to the state of the economy.
    pub price_sensitivity: f32,
    /// Share of the going rent buyers count for vacant space.
    pub vacant_value: f64,
    /// Floor under prices, as a share of what building costs.
    pub scrap_value: f64,
    /// Lawyers and agents, on each purchase and each sale.
    pub deal_fee: f64,
    /// Yearly interest, and the most the bank lends against property.
    pub loan_rate: f64,
    pub max_loan: f64,
    pub forced_sale_discount: f64,
}

/// What landlords and tenants agree to, and how the player's offices are let.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseCfg {
    /// Usual length of a lease, per sector.
    pub term_years: [f32; NS],
    /// Yearly increase written into a lease.
    pub yearly_rise: f32,
    /// Rent held as a deposit, in days.
    pub deposit_days: u32,
    /// Leaving early costs this many days' rent, or what is left of the lease if that is less.
    pub break_days: u32,
    /// How long before the end the two sides start talking, and the tenant may go for nothing.
    pub notice_days: u32,
    /// Chance per day that a founder comes to see one of the player's vacant offices.
    pub applicant_rate: f32,
    pub max_applicants: u32,
    /// How long an applicant waits for an answer.
    pub applicant_days: u32,
    /// What the letting agent charges for each let, in days' rent.
    pub agent_fee_days: u32,
    /// How fast other landlords come down on empty space, and how far at most.
    pub discount_per_year: f32,
    pub deepest_discount: f32,
    /// Offices the player rents from other landlords to sublet.
    pub head_term_years: f32,
    pub head_break_days: u32,
}

/// Shared workspaces: desks by the day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceCfg {
    pub desks_per_bay: u16,
    /// Usual price of a desk for the day.
    pub price: f32,
    /// How hard custom reacts to the price.
    pub price_sensitivity: f32,
    /// Host, coffee, broadband: per bay per day.
    pub running_cost: f32,
    pub fit_cost: f32,
    /// Freelancers around each tower in normal times, and how many more there are in a slump.
    pub freelancers: f32,
    pub recession_boost: f32,
    /// How attractive working from home is, measured in desks.
    pub stay_home: f32,
    pub patience_minutes: f32,
    /// Days to build up a regular crowd.
    pub ramp_days: u32,
    /// Chance per guest per day that one of them applies for an office of their own.
    pub graduate_rate: f32,
    /// Share of the going rent that property buyers count for a workspace.
    pub value: f64,
    /// What a guest wants to buy from each sector per day.
    pub needs: [f32; NS],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinanceCfg {
    pub landlord_initial: f64,
    pub vc_initial: f64,
    pub vc_inflow: f64,
    pub vc_cap: f64,
    pub landlord_vc_share: f64,
    pub household_leak: f64,
    pub maintenance_per_suite: f64,
    pub build_cost_per_suite: f64,
    /// Share of cash above the savings target that a firm returns to the venture pool each day.
    pub dividend_rate: f64,
}

/// Per-sector unit economics, one column per sector.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectorTable {
    pub wage: [f32; NS],
    pub output_per_head: [f32; NS],
    /// Cost of opening the doors each day: utilities, cleaning, cash-up, licences.
    pub overhead: [f32; NS],
    /// Everything else a member of staff costs per day: software, vehicles, insurance,
    /// marketing, utilities. Paid outside the city.
    pub running_costs: [f32; NS],
    /// How large surprise bills are in this trade, next to `firm.shock_days`.
    pub risk: [f32; NS],
    /// Staff minutes spent opening up and closing down each day.
    pub setup_minutes: [f32; NS],
    /// Cost of goods sold, as a share of sales.
    pub cogs_share: [f32; NS],
    /// Days of stock a firm tries to keep on the shelf.
    pub stock_days: [f32; NS],
    /// Fraction of stock that spoils or dates each day.
    pub spoilage: [f32; NS],
    /// How long a customer will travel: `exp(-minutes / patience)` of them still come.
    pub patience_minutes: [f32; NS],
    /// Average sale per customer visit, which sets how many people ride the elevator.
    pub spend_per_visit: [f32; NS],
    /// Days between signing the lease and opening ...
    pub fitout_days: [u16; NS],
    /// ... and what the builders charge.
    pub fitout_cost: [f32; NS],
    pub seed_capital: [f32; NS],
    pub startup_headcount: [u16; NS],
    pub birth_threshold: [f32; NS],
    pub external_demand: [f32; NS],
    pub external_lobby_share: [f32; NS],
    pub household_paid: [bool; NS],
    /// Premium remote clients pay for an address at the top of the tower.
    pub height_prestige: [f32; NS],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeedsCfg {
    /// `matrix[a][s]`: sector-s demand per head of a sector-a firm.
    pub matrix: [[f32; NS]; NS],
}

impl Default for SimConfig {
    fn default() -> Self {
        Self::from_toml(DEFAULT_TOML).expect("embedded default.toml is valid")
    }
}

impl SimConfig {
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let mut cfg: SimConfig = toml::from_str(text).map_err(|e| e.to_string())?;
        cfg.sanitize();
        Ok(cfg)
    }

    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_toml(&text)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("config serialises")
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, self.to_toml()).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The reference benchmark city from the handover spec: 10 towers x 100 floors x
    /// 20 suites (20,000 suites), fully built, with outside demand and infrastructure
    /// scaled up so the towers actually fill.
    pub fn benchmark_city() -> Self {
        let mut cfg = Self::default();
        cfg.world.towers = 10;
        cfg.world.floors = 100;
        cfg.world.suites_per_floor = 20;
        cfg.world.initial_built_floors = vec![100];
        for d in &mut cfg.sectors.external_demand {
            *d *= 25.0;
        }
        cfg.elevator.initial_cars = 60;
        cfg.elevator.floors_per_car = 0;
        cfg.elevator.persons_per_car = 24.0; // double-deck
        cfg.travel.ride_minutes_per_floor = 0.025; // express cars
        cfg.finance.vc_initial *= 25.0;
        cfg.finance.vc_inflow *= 25.0;
        cfg.finance.vc_cap *= 25.0;
        cfg.sanitize();
        cfg
    }

    pub fn elevator_column(&self) -> usize {
        self.world
            .elevator_column
            .unwrap_or(self.world.suites_per_floor / 2)
            .min(self.world.suites_per_floor.saturating_sub(1))
    }

    /// Clamp every parameter into the range where the model is well defined.
    pub fn sanitize(&mut self) {
        let w = &mut self.world;
        w.towers = w.towers.clamp(1, 64);
        w.floors = w.floors.clamp(2, 200);
        w.suites_per_floor = w.suites_per_floor.clamp(3, 64);

        let t = &mut self.travel;
        t.walk_minutes_per_suite = t.walk_minutes_per_suite.clamp(0.0, 10.0);
        t.stairs_minutes_per_floor = t.stairs_minutes_per_floor.clamp(0.01, 10.0);
        t.ride_minutes_per_floor = t.ride_minutes_per_floor.clamp(0.0, 10.0);
        t.stop_minutes = t.stop_minutes.clamp(0.0, 10.0);
        t.workday_minutes = t.workday_minutes.clamp(60.0, 1440.0);
        t.staff_trips = t.staff_trips.clamp(0.0, 20.0);

        let r = &mut self.rent;
        r.base = r.base.max(0.0);
        r.height_premium = r.height_premium.max(0.0);
        r.lobby_premium = r.lobby_premium.max(0.0);
        r.scarcity = r.scarcity.max(0.0);
        r.exponent = r.exponent.clamp(0.25, 12.0);

        let m = &mut self.market;
        m.epsilon_unserved = m.epsilon_unserved.max(1e-3);
        m.input_dependency = m.input_dependency.clamp(0.0, 0.95);
        m.noise = m.noise.clamp(0.0, 0.5);

        let b = &mut self.birth;
        b.founding_rate = b.founding_rate.clamp(0.0, 1.0);
        b.stigma_decay = b.stigma_decay.clamp(0.0, 0.999);
        b.stigma_penalty = b.stigma_penalty.max(0.0);
        b.mutation = b.mutation.clamp(0.0, 0.5);
        b.first_year_cushion = b.first_year_cushion.clamp(-1.0e4, 365.0);
        b.least_prudence = b.least_prudence.clamp(0.0, 10.0);
        b.stress = b.stress.clamp(0.0, 0.9);
        b.max_backing = b.max_backing.clamp(1.0, 10.0);
        b.max_elevator_load = b.max_elevator_load.max(0.0);

        let v = &mut self.evolution;
        v.learning = v.learning.clamp(0.0, 1.0);
        v.copy_share = v.copy_share.clamp(0.0, 1.0);
        v.copy_error = v.copy_error.clamp(0.0, 1.0);
        v.cost_days = v.cost_days.clamp(0.0, 60.0);
        v.trial_days = v.trial_days.clamp(1, 3650);
        v.curiosity = v.curiosity.clamp(0.0, 1.0);
        v.respect_for_savings = v.respect_for_savings.clamp(0.0, 10.0);
        v.brittleness = v.brittleness.clamp(0.0, 8.0);

        let f = &mut self.firm;
        f.suite_max_heads = f.suite_max_heads.clamp(1, 2000);
        f.growth_step = f.growth_step.clamp(0.0, 1.0);
        f.brand_initial = f.brand_initial.clamp(0.05, 1.0);
        f.brand_days = f.brand_days.max(1);
        f.payday_every = f.payday_every.clamp(1, 365);
        f.rent_every = f.rent_every.clamp(1, 365);
        f.reserve_days = f.reserve_days.clamp(0.0, 3650.0);
        f.hire_reserve_days = f.hire_reserve_days.clamp(0.0, 3650.0);
        f.shock_chance = f.shock_chance.clamp(0.0, 1.0);
        f.shock_days = f.shock_days.clamp(0.0, 365.0);
        f.hire_utilization = f.hire_utilization.clamp(0.0, 4.0);
        f.fire_utilization = f.fire_utilization.clamp(0.0, f.hire_utilization);
        f.moving_cost = f.moving_cost.max(0.0);
        f.relocate_payback_days = f.relocate_payback_days.max(1.0);
        f.relocate_candidates = f.relocate_candidates.min(32);

        let e = &mut self.elevator;
        e.persons_per_car = e.persons_per_car.clamp(1.0, 200.0);
        e.rush_minutes = e.rush_minutes.clamp(1.0, 600.0);
        e.stops_per_trip = e.stops_per_trip.clamp(1.0, 60.0);
        e.visitor_rush_share = e.visitor_rush_share.clamp(0.0, 1.0);
        e.initial_cars = e.initial_cars.clamp(1, 64);
        e.crowding = e.crowding.clamp(0.0, 100.0);
        e.car_cost = e.car_cost.max(0.0);

        let c = &mut self.macro_cycle;
        c.amplitude = c.amplitude.clamp(0.0, 0.95);
        c.period = c.period.max(2);
        c.start_year = c.start_year.clamp(1990, 2024);
        c.economy_sensitivity = c.economy_sensitivity.clamp(0.0, 20.0);
        c.remix = c.remix.clamp(0.0, 1.0);
        c.growth = c.growth.clamp(0.0, 1.5);
        c.trend_smoothing = c.trend_smoothing.clamp(10.0, 1.0e7);
        for x in &mut c.sensitivity {
            *x = x.clamp(0.0, 20.0);
        }

        let p = &mut self.property;
        p.player_initial = p.player_initial.max(0.0);
        for x in p.initial_condition.iter_mut() {
            *x = x.clamp(0.0, 1.0);
        }
        p.max_bays = p.max_bays.clamp(1, 8);
        p.larger_offices = p.larger_offices.clamp(0.0, 1.0);
        for k in 0..NS {
            p.size_min[k] = p.size_min[k].clamp(1, 8);
            p.size_max[k] = p.size_max[k].clamp(p.size_min[k], 8);
            p.fit_cost[k] = p.fit_cost[k].max(0.0);
        }
        for x in [&mut p.size_bonus, &mut p.fit_bonus, &mut p.fit_rent, &mut p.condition_rent, &mut p.condition_output] {
            *x = x.clamp(0.0, 1.5);
        }
        p.size_penalty = p.size_penalty.clamp(0.0, 0.12);
        p.fit_penalty = p.fit_penalty.clamp(0.0, 0.9);
        p.fit_saving = p.fit_saving.clamp(0.0, 1.0);
        p.wear_per_year = p.wear_per_year.clamp(0.0, 1.0);
        p.strip_cost = p.strip_cost.max(0.0);
        p.renovate_cost = p.renovate_cost.max(0.0);
        p.wall_cost = p.wall_cost.max(0.0);
        p.cap_rate = p.cap_rate.clamp(0.01, 1.0);
        p.price_sensitivity = p.price_sensitivity.clamp(0.0, 40.0);
        p.vacant_value = p.vacant_value.clamp(0.0, 1.0);
        p.scrap_value = p.scrap_value.clamp(0.0, 1.0);
        p.deal_fee = p.deal_fee.clamp(0.0, 0.5);
        p.loan_rate = p.loan_rate.clamp(0.0, 1.0);
        p.max_loan = p.max_loan.clamp(0.0, 0.9);
        p.forced_sale_discount = p.forced_sale_discount.clamp(0.0, 0.9);

        let l = &mut self.lease;
        for x in &mut l.term_years {
            *x = x.clamp(1.0, 25.0);
        }
        l.yearly_rise = l.yearly_rise.clamp(0.0, 0.2);
        l.deposit_days = l.deposit_days.min(365);
        l.break_days = l.break_days.min(3650);
        l.notice_days = l.notice_days.clamp(1, 300);
        l.applicant_rate = l.applicant_rate.clamp(0.0, 1.0);
        l.max_applicants = l.max_applicants.clamp(1, 12);
        l.applicant_days = l.applicant_days.clamp(2, 365);
        l.agent_fee_days = l.agent_fee_days.min(365);
        l.discount_per_year = l.discount_per_year.clamp(0.0, 10.0);
        l.deepest_discount = l.deepest_discount.clamp(0.0, 0.9);
        l.head_term_years = l.head_term_years.clamp(0.25, 25.0);
        l.head_break_days = l.head_break_days.min(3650);

        let k = &mut self.workspace;
        k.desks_per_bay = k.desks_per_bay.clamp(1, 60);
        k.price = k.price.clamp(0.5, 50.0);
        k.price_sensitivity = k.price_sensitivity.clamp(0.0, 8.0);
        k.running_cost = k.running_cost.max(0.0);
        k.fit_cost = k.fit_cost.max(0.0);
        k.freelancers = k.freelancers.clamp(0.0, 5000.0);
        k.recession_boost = k.recession_boost.clamp(0.0, 4.0);
        k.stay_home = k.stay_home.max(1.0);
        k.patience_minutes = k.patience_minutes.clamp(0.1, 240.0);
        k.ramp_days = k.ramp_days.max(1);
        k.graduate_rate = k.graduate_rate.clamp(0.0, 1.0);
        k.value = k.value.clamp(0.0, 1.0);
        for x in &mut k.needs {
            *x = x.max(0.0);
        }

        let fin = &mut self.finance;
        fin.landlord_initial = fin.landlord_initial.max(0.0);
        fin.vc_initial = fin.vc_initial.max(0.0);
        fin.vc_inflow = fin.vc_inflow.max(0.0);
        fin.vc_cap = fin.vc_cap.max(0.0);
        fin.landlord_vc_share = fin.landlord_vc_share.clamp(0.0, 1.0);
        fin.household_leak = fin.household_leak.clamp(0.0, 1.0);
        fin.maintenance_per_suite = fin.maintenance_per_suite.max(0.0);
        fin.build_cost_per_suite = fin.build_cost_per_suite.max(0.0);
        fin.dividend_rate = fin.dividend_rate.clamp(0.0, 1.0);

        let s = &mut self.sectors;
        for k in 0..NS {
            s.wage[k] = s.wage[k].max(0.0);
            s.output_per_head[k] = s.output_per_head[k].max(0.0);
            s.overhead[k] = s.overhead[k].max(0.0);
            s.running_costs[k] = s.running_costs[k].max(0.0);
            s.risk[k] = s.risk[k].clamp(0.0, 10.0);
            s.setup_minutes[k] = s.setup_minutes[k].clamp(0.0, 480.0);
            s.cogs_share[k] = s.cogs_share[k].clamp(0.0, 0.95);
            s.stock_days[k] = s.stock_days[k].clamp(1.0, 120.0);
            s.spoilage[k] = s.spoilage[k].clamp(0.0, 1.0);
            s.patience_minutes[k] = s.patience_minutes[k].clamp(0.05, 240.0);
            s.spend_per_visit[k] = s.spend_per_visit[k].max(0.1);
            s.fitout_days[k] = s.fitout_days[k].min(365);
            s.fitout_cost[k] = s.fitout_cost[k].max(0.0);
            s.seed_capital[k] = s.seed_capital[k].max(0.0);
            s.startup_headcount[k] = s.startup_headcount[k].clamp(1, self.firm.suite_max_heads);
            s.birth_threshold[k] = s.birth_threshold[k].max(1e-3);
            s.external_demand[k] = s.external_demand[k].max(0.0);
            s.external_lobby_share[k] = s.external_lobby_share[k].clamp(0.0, 1.0);
            s.height_prestige[k] = s.height_prestige[k].clamp(0.0, 4.0);
            for a in 0..NS {
                self.needs.matrix[a][k] = self.needs.matrix[a][k].max(0.0);
            }
        }
    }
}
