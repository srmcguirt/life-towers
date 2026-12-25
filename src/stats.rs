//! Per-tick telemetry.

use serde::{Deserialize, Serialize};

use crate::config::NS;
use crate::property::Portfolio;
use crate::world::{Money, TowerWorld, credits};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TickStats {
    pub tick: u64,
    pub macro_multiplier: f32,

    pub firms: [u32; NS],
    pub heads: [u32; NS],
    pub births: [u32; NS],
    pub deaths: [u32; NS],
    /// Sum of the ages (days since the lease was signed) of the firms that died today.
    pub death_age_sum: [u32; NS],
    pub relocations: u32,
    /// The player's tenants: leases up for renewal soon, leases renewed anywhere, and
    /// tenants who left because their lease was not.
    pub renewals_due: u32,
    pub renewed: u32,
    pub moved_away: u32,
    /// People asking for one of the player's offices.
    pub applicants: u32,
    /// Businesses that copied a trait from a neighbour today, or tried something at random.
    pub copied: u32,
    pub experiments: u32,
    /// Guests in the player's shared workspaces, and what they paid.
    pub desk_guests: u32,
    pub desk_takings: Money,
    /// Businesses that finished fitting out and opened today.
    pub openings: u32,
    pub failed_in_fitout: u32,
    /// Signed a lease, not open yet.
    pub fitting_out: u32,

    pub built: u32,
    pub occupied: u32,
    /// Mean rent paid per occupied suite.
    pub mean_rent: f32,
    pub max_elevator_load: f32,
    /// Longest average elevator wait of any tower, in minutes.
    pub max_wait: f32,
    /// Mean one-way trip from the street to the desk, per employee, in minutes.
    pub mean_commute: f32,
    /// Median runway of trading firms, in days of fixed costs, and how many hold under 30.
    pub median_runway: f32,
    pub thin_runway: u32,

    /// Raw demand raised this tick, per sector, and how much of it was served.
    pub demand: [f32; NS],
    pub served: [f32; NS],
    /// Sales actually paid out to each sector's firms.
    pub revenue: [Money; NS],
    /// Part of this tick's sales paid by customers outside the city.
    pub external_sales: Money,
    pub rent_paid: Money,
    pub wages_paid: Money,
    /// Profit owners took home.
    pub owner_draw: Money,
    /// Stock bought in, and stock sold or spoiled, at cost.
    pub goods_bought: Money,
    pub goods_used: Money,
    /// Unexpected bills.
    pub shocks: Money,
    pub dividends: Money,
    /// Losses nobody inside the city could absorb.
    pub bad_debt: Money,

    pub player: Money,
    pub loan: Money,
    pub portfolio: Portfolio,
    /// Rent the player's tenants paid today.
    pub player_rent: Money,
    pub floors_foreclosed: u32,
    pub landlord: Money,
    pub vc_pool: Money,
    pub households: Money,
    pub deposits: Money,
    pub firm_cash: Money,

    pub mean_efficiency: f32,
    pub mean_capacity_factor: f32,
    pub mean_rent_tolerance: f32,
    pub mean_savings_rate: f32,
    /// In the order of `evolve::TRAIT_NAMES`.
    pub traits: [f32; 6],
    pub latest_generation: u32,
}

impl TickStats {
    pub fn snapshot(world: &TowerWorld) -> Self {
        let mut s = TickStats { tick: world.tick, macro_multiplier: world.macro_multiplier(), ..Default::default() };
        s.fill_from(world);
        s
    }

    /// Fill in everything that is a pure function of the world's current state.
    pub fn fill_from(&mut self, world: &TowerWorld) {
        let pop = &world.pop;
        self.firms = [0; NS];
        self.heads = [0; NS];
        let mut runways: Vec<f32> = Vec::with_capacity(pop.len());
        let (mut save, mut commute) = (0.0f64, 0.0f64);
        self.fitting_out = 0;
        let (mut eff, mut cap, mut tol, mut rent) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for i in 0..pop.len() {
            let a = pop.sector[i].idx();
            self.firms[a] += 1;
            self.heads[a] += pop.headcount[i] as u32;
            eff += pop.efficiency[i] as f64;
            cap += pop.capacity_factor[i] as f64;
            tol += pop.rent_tolerance[i] as f64;
            save += pop.savings_rate[i] as f64;
            commute += pop.headcount[i] as f64 * world.minutes_from_street(pop.suite_idx[i] as usize) as f64;
            if pop.is_trading(i) && pop.burn[i] > 0 {
                runways.push(pop.runway_days(i));
            } else if !pop.is_trading(i) {
                self.fitting_out += 1;
            }
            rent += credits(pop.lease[i].rent);
        }
        let n = pop.len().max(1) as f64;
        self.traits = world.mean_traits();
        self.latest_generation = pop.lineage.iter().map(|l| l.generation).max().unwrap_or(0);
        self.mean_efficiency = (eff / n) as f32;
        self.mean_capacity_factor = (cap / n) as f32;
        self.mean_rent_tolerance = (tol / n) as f32;
        self.occupied = world.floor_occupied.iter().map(|&o| o as u32).sum();
        self.mean_rent = (rent / self.occupied.max(1) as f64) as f32;
        self.mean_savings_rate = (save / n) as f32;
        self.mean_commute = (commute / self.total_heads().max(1) as f64) as f32;
        self.thin_runway = runways.iter().filter(|&&r| r < 30.0).count() as u32;
        let mid = runways.len() / 2;
        self.median_runway = if runways.is_empty() { 0.0 } else { *runways.select_nth_unstable_by(mid, f32::total_cmp).1 };
        self.built = world.built_count() as u32;
        self.max_elevator_load = world.elevators.iter().map(|e| e.load).fold(0.0, f32::max);
        self.max_wait = world.elevators.iter().map(|e| e.wait).fold(0.0, f32::max);
        self.player = world.ledger.player;
        self.loan = world.ledger.loan;
        self.portfolio = world.portfolio();
        self.landlord = world.ledger.landlord;
        self.vc_pool = world.ledger.vc_pool;
        self.households = world.ledger.households;
        self.deposits = world.ledger.deposits;
        self.applicants = world.applicants.len() as u32;
        self.desk_guests = world.workspaces.iter().map(|w| w.guests as u32).sum();
        self.firm_cash = world.firm_cash_total();
    }

    /// The player's cash and property, less what they owe.
    pub fn net_worth(&self) -> Money {
        self.player + self.portfolio.value - self.loan
    }

    pub fn total_firms(&self) -> u32 {
        self.firms.iter().sum()
    }

    pub fn total_heads(&self) -> u32 {
        self.heads.iter().sum()
    }

    pub fn occupancy(&self) -> f32 {
        if self.built > 0 { self.occupied as f32 / self.built as f32 } else { 0.0 }
    }
}
