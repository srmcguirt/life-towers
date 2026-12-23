//! The four-phase deterministic tick. One tick is one day.
//!
//! 1. **Emit & travel** - elevator waits and trip times are worked out, businesses
//!    deposit demand and capacity, and each tower rations demand across the firms its
//!    people are willing to walk or ride to (parallel per tower).
//! 2. **Sense** - read-only: every firm settles its day (sales, cost of goods, bills
//!    falling due, savings), every vacant suite weighs founding a business (parallel).
//! 3. **Auction** - contested relocations and greedy spawn suppression (sequential,
//!    over a deterministically sorted list).
//! 4. **Commit** - money moves, bankrupt firms are compacted out with `swap_remove`,
//!    new leases are appended.
//!
//! Phases 1-3 never mutate the business roster or the grid, so there is no
//! update-order bias: every decision in a tick is made against the same snapshot.
//!
//! ## Market clearing
//!
//! With `W` the (symmetric) willingness-to-travel operator from [`crate::fields`], `d`
//! the demand raised at each suite and `A` each firm's capacity (its attractiveness),
//! for one sector:
//!
//! ```text
//! reach    = W A                            capacity people here would travel to
//! R(u)     = d(u) / (reach(u) + eps)        demand per unit of attractiveness
//! load_j   = (W R)(v_j) + remote term       demand share won / capacity
//! sold_j   = A_j * min(1, load_j)           a firm cannot sell more than it can make
//! fill(u)  = (W (A g))(u) / (reach(u) + eps),   g_j = sold_j / (A_j * load_j)
//! ```
//!
//! This is the spec's `Captured_i = D * Attr_i / (sum_j Attr_j + eps_unserved)` evaluated
//! with fields instead of per-pair sums, plus a capacity cap. Because `W` is symmetric,
//! `sum_u d(u) * fill(u) == sum_j sold_j`: what buyers pay is what sellers receive,
//! whatever the iteration order. Integer cents are then split pro rata, with the
//! sub-cent remainder carried in `Ledger::clearing`.
//!
//! Remote clients (the part of external demand that does not walk in through the
//! lobby) form one extra market per tower with no travel in it, rationed the same way.
//!
//! ## A firm's day
//!
//! Sales are capped by staff hours (less travel and opening up) and by stock on the
//! shelf. Rent and wages are run up daily but fall due monthly and fortnightly, so a
//! firm that has not saved can be profitable on paper and still fail on a bill day.
//! Savings also decide whether it can restock, hire, and survive an unexpected bill.

use rayon::prelude::*;

use crate::config::NS;
use crate::rng::{self, Stream};
use crate::stats::TickStats;
use crate::lease::Terms;
use crate::world::{Money, Sector, TowerWorld, Traits, cents, credits};

pub const NO_TARGET: u32 = u32::MAX;

/// 1/1024-credit fixed point for sums that must not depend on visiting order.
#[inline]
fn fixed(x: f32) -> i64 {
    (x as f64 * 1024.0).round() as i64
}

#[inline]
fn unfixed(q: i64) -> f32 {
    (q as f64 / 1024.0) as f32
}

/// What a firm decided this tick (phase 2 output).
#[derive(Clone, Copy, Debug, Default)]
pub struct OperateIntent {
    pub id: u32,
    pub revenue: Money,
    /// Net change in cash, after the dividend.
    pub cash_delta: Money,
    pub bankrupt: bool,
    pub new_headcount: u16,
    pub relocate_target: u32,
    pub relocate_gain: f32,
    /// Cash returned to the venture pool (already subtracted from `cash_delta`).
    pub dividend: Money,
    /// Profit the owner took home (already subtracted from `cash_delta`).
    pub draw: Money,
    /// Accrual-basis profit for the day, before the owner's draw and dividends.
    pub profit: Money,
    pub rent_paid: Money,
    pub wages_paid: Money,
    pub rent_due: Money,
    pub payroll_due: Money,
    pub burn: Money,
    /// Goods bought in today, and goods used up (sold or spoiled).
    pub restock: Money,
    pub cogs: Money,
    pub inventory: Money,
    /// Unexpected bill.
    pub shock: Money,
}

/// A vacant suite's bid to host a new business (phase 2 output).
#[derive(Clone, Copy, Debug)]
pub struct SpawnIntent {
    pub target_suite: u32,
    pub sector: Sector,
    /// Size of the office.
    pub bays: u8,
    /// Unmet demand relative to the birth threshold; founding needs `> 1`.
    pub unmet_score: f32,
    /// Unmet demand in field units.
    pub unmet: f32,
    /// Profit per tick the founder expects once established.
    pub projected_margin: f32,
    /// What investors put in, deposit included.
    pub capital: Money,
    pub tie_break_hash: u64,
}

/// A firm's side of the ledger before revenue is known.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Sense {
    weight: f64,
    rent: Money,
    payroll: Money,
    overhead: Money,
    b2b: [Money; NS],
    household: [Money; NS],
    input_fill: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TowerOut {
    ext_served: [f64; NS],
    demand: [f64; NS],
    served: [f64; NS],
}

/// Scratch space reused across ticks so the steady state allocates almost nothing.
#[derive(Default)]
pub(crate) struct Workspace {
    senses: Vec<Sense>,
    intents: Vec<OperateIntent>,
    spawn_intents: Vec<SpawnIntent>,
    accepted_spawns: Vec<SpawnIntent>,
    accepted_relocs: Vec<(u32, u32)>,
    reloc_bids: Vec<(f32, u64, u32, u32)>,
    pending_remote: Vec<[f32; NS]>,
    claim_stamp: Vec<u64>,
    tower_out: Vec<TowerOut>,
    ext_lobby: Vec<[f32; NS]>,
    remote_sold: Vec<[f32; NS]>,
    /// Fixed-point accumulators: integer sums do not depend on the order firms are visited in.
    remote_acc: Vec<[i64; NS]>,
    planned_raw: Vec<f32>,
    /// Offices anyone could move into today, by anchor.
    vacancies: Vec<u32>,
    pools: [Money; NS],
    weights: [f64; NS],
    ext_paid: [Money; NS],
    household_paid: [Money; NS],
    overhead_total: Money,
}

impl TowerWorld {
    /// Advance the city by one tick.
    pub fn step(&mut self) {
        let t0 = std::time::Instant::now();
        self.phase1_emit_and_travel();
        let t1 = std::time::Instant::now();
        self.phase2_sense();
        let t2 = std::time::Instant::now();
        self.phase3_auction();
        let t3 = std::time::Instant::now();
        self.phase4_commit();
        let t4 = std::time::Instant::now();
        for (acc, d) in self.phase_nanos.iter_mut().zip([t1 - t0, t2 - t1, t3 - t2, t4 - t3]) {
            *acc += d.as_nanos() as u64;
        }
        #[cfg(debug_assertions)]
        if let Err(v) = self.check_invariants() {
            panic!("invariant violated at tick {}: {v:?}", self.tick);
        }
    }

    pub fn run(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.step();
        }
    }

    /// Intents from the most recent tick: every firm's, and the startups that won a lease.
    pub fn last_intents(&self) -> (&[OperateIntent], &[SpawnIntent]) {
        (&self.ws.intents, &self.ws.accepted_spawns)
    }

    // ------------------------------------------------------------------
    // Phase 1: travel times, need emission, demand rationing
    // ------------------------------------------------------------------
    fn phase1_emit_and_travel(&mut self) {
        let (nt, nf, nsu) = (self.num_towers, self.floors, self.suites_per_floor);
        let per_tower = nf * nsu;
        let n = self.pop.len();
        let eps = self.cfg.market.epsilon_unserved;

        self.cycle = self.history.cycle(&self.cfg.macro_cycle, self.tick);
        self.refresh_travel();
        self.refresh_rent();
        self.open_workspaces();
        let guest_needs = self.guest_needs();

        // Capacity of every firm (a pure per-firm function, so it runs in parallel):
        // staff hours left after the trip in and opening up, then whatever stock allows.
        {
            let mut supply = std::mem::take(&mut self.pop.supply);
            let mut labour = std::mem::take(&mut self.pop.labour);
            let world = &*self;
            let pop = &world.pop;
            let cfg = &world.cfg;
            (&mut supply, &mut labour).into_par_iter().enumerate().with_min_len(1024).for_each(|(i, (supply, labour))| {
                let a = pop.sector[i].idx();
                let inputs = 1.0 - cfg.market.input_dependency * (1.0 - pop.input_fill[i]);
                let jitter = if cfg.market.noise > 0.0 {
                    1.0 + cfg.market.noise * rng::signed_unit(world.seed, world.tick, pop.uid[i], Stream::Noise)
                } else {
                    1.0
                };
                let lean = 1.0 / pop.efficiency[i].sqrt();
                *labour = pop.headcount[i] as f32
                    * cfg.sectors.output_per_head[a]
                    * pop.capacity_factor[i]
                    * lean
                    * world.brand(pop.days_open[i])
                    * world.productive_share(pop.suite_idx[i] as usize, a)
                    * world.suitability(pop.suite_idx[i] as usize, a)
                    * inputs
                    * jitter;
                let cogs = cfg.sectors.cogs_share[a];
                let shelf = if cogs > 0.0 { credits(pop.inventory[i]) as f32 / cogs } else { f32::INFINITY };
                *supply = labour.min(shelf);
            });
            self.pop.supply = supply;
            self.pop.labour = labour;
        }

        // Deposit: D_s(v_i) = H_i * M_need[a, s],  C_a(v_i) = Capacity(i).
        self.demand_raw.fill(0.0);
        self.supply_raw.fill(0.0);
        self.ws.planned_raw.clear();
        self.ws.planned_raw.resize(self.demand_raw.len(), 0.0);
        self.ws.remote_acc.clear();
        self.ws.remote_acc.resize(nt, [0; NS]);
        let mut planned_acc = vec![[0i64; NS]; nt];
        for i in 0..n {
            let v = self.pop.suite_idx[i] as usize;
            let a = self.pop.sector[i].idx();
            let h = self.pop.headcount[i] as f32;
            let need = &self.cfg.needs.matrix[a];
            let cell = &mut self.demand_raw[v * NS..v * NS + NS];
            for s in 0..NS {
                cell[s] += h * need[s];
            }
            let capacity = self.pop.supply[i];
            self.supply_raw[v * NS + a] = capacity;
            let slot = v / nsu;
            self.ws.remote_acc[slot / nf][a] += fixed(capacity * self.prestige(a, slot % nf));
            if self.pop.days_open[i] < self.cfg.firm.brand_days {
                let mature = self.mature_capacity(a) * self.bays_of(v) as f32;
                let coming = (mature - capacity).max(0.0);
                self.ws.planned_raw[v * NS + a] = coming;
                planned_acc[slot / nf][a] += fixed(coming);
            }
        }
        for &(j, want) in &guest_needs {
            self.demand_raw[j] += want;
        }
        for t in 0..nt {
            for s in 0..NS {
                self.remote_reach[t][s] = unfixed(self.ws.remote_acc[t][s]);
                self.remote_planned[t][s] = unfixed(planned_acc[t][s]);
            }
        }

        // Demand arriving from outside each tower: part walks in through the lobby,
        // the rest are remote clients that any firm in the tower can serve.
        self.ws.ext_lobby.resize(nt, [0.0; NS]);
        for t in 0..nt {
            let lobby_n = self.floor_built[t * nf] as f32;
            for s in 0..NS {
                let total = self.cfg.sectors.external_demand[s] * self.cycle.sectors[s] * self.cycle.growth[s] * self.demand_shock[s];
                let share = self.cfg.sectors.external_lobby_share[s];
                self.ws.ext_lobby[t][s] = if lobby_n > 0.0 { total * share / lobby_n } else { 0.0 };
                let want = if self.tower_built[t] > 0 { total * (1.0 - share) } else { 0.0 };
                let reach = self.remote_reach[t][s];
                self.remote_demand[t][s] = want;
                self.remote_capture[t][s] = if reach > 0.0 { want / (reach + eps) } else { 0.0 };
            }
        }

        // One task per tower: towers share no hallways or shafts, so they are independent.
        let chunk = per_tower * NS;
        // 1a. Spread demand and capacity as far as people will travel, then the rationing
        //     ratio R = d / (reach + eps).
        {
            let travel = &self.travel;
            let ext_lobby = &self.ws.ext_lobby;
            (
                self.demand_raw.par_chunks_mut(chunk),
                self.supply_raw.par_chunks(chunk),
                self.sector_demand.par_chunks_mut(chunk),
                self.sector_supply.par_chunks_mut(chunk),
                self.capture.par_chunks_mut(chunk),
                self.scratch.par_chunks_mut(chunk),
                self.built_mask.par_chunks(per_tower),
                (self.planned_supply.par_chunks_mut(chunk), self.ws.planned_raw.par_chunks(chunk)),
            )
                .into_par_iter()
                .enumerate()
                .for_each(|(t, (draw, sraw, demand, supply, capture, scratch, built, (planned, planned_raw)))| {
                    let kernel = &travel[t];
                    let lobby = ext_lobby[t];
                    for i in 0..nsu {
                        if built[i] > 0.0 {
                            let cell = &mut draw[i * NS..i * NS + NS];
                            for s in 0..NS {
                                cell[s] += lobby[s];
                            }
                        }
                    }
                    demand.copy_from_slice(draw);
                    kernel.apply(demand, scratch, built, nsu);
                    supply.copy_from_slice(sraw);
                    kernel.apply(supply, scratch, built, nsu);
                    for j in 0..chunk {
                        capture[j] = if supply[j] > 0.0 { draw[j] / (supply[j] + eps) } else { 0.0 };
                    }
                    kernel.apply(capture, scratch, built, nsu);
                    planned.copy_from_slice(planned_raw);
                    if planned.iter().any(|&p| p > 0.0) {
                        kernel.apply(planned, scratch, built, nsu);
                    }
                });
        }

        // 1b. Each firm's demand share relative to its capacity, and what it can actually sell.
        {
            let mut load_factor = std::mem::take(&mut self.pop.load_factor);
            let world = &*self;
            load_factor.par_iter_mut().enumerate().with_min_len(1024).for_each(|(i, out)| {
                let v = world.pop.suite_idx[i] as usize;
                let a = world.pop.sector[i].idx();
                let slot = v / nsu;
                *out = world.capture[v * NS + a] + world.prestige(a, slot % nf) * world.remote_capture[slot / nf][a];
            });
            self.pop.load_factor = load_factor;
        }
        self.ws.remote_sold.clear();
        self.ws.remote_sold.resize(nt, [0.0; NS]);
        self.ws.remote_acc.clear();
        self.ws.remote_acc.resize(nt, [0; NS]);
        for i in 0..n {
            let v = self.pop.suite_idx[i] as usize;
            let a = self.pop.sector[i].idx();
            let load = self.pop.load_factor[i];
            // Oversubscribed firms serve only capacity / share of each customer's order.
            let delivered = if load > 1.0 { self.pop.supply[i] / load } else { self.pop.supply[i] };
            self.supply_raw[v * NS + a] = delivered;
            self.pop.visitors[i] = delivered * self.capture[v * NS + a] / self.cfg.sectors.spend_per_visit[a];
            let slot = v / nsu;
            self.ws.remote_acc[slot / nf][a] += fixed(delivered * self.prestige(a, slot % nf));
        }
        for t in 0..nt {
            for s in 0..NS {
                self.ws.remote_sold[t][s] = unfixed(self.ws.remote_acc[t][s]);
            }
        }

        // 1c. Carry what is deliverable back to the buyers: fill = W(A g) / (reach + eps).
        let mut tower_out = std::mem::take(&mut self.ws.tower_out);
        {
            let travel = &self.travel;
            let ext_lobby = &self.ws.ext_lobby;
            (
                self.demand_raw.par_chunks(chunk),
                self.supply_raw.par_chunks(chunk),
                self.sector_demand.par_chunks(chunk),
                self.sector_supply.par_chunks(chunk),
                self.fill.par_chunks_mut(chunk),
                self.scratch.par_chunks_mut(chunk),
                self.foot_traffic.par_chunks_mut(per_tower),
                self.built_mask.par_chunks(per_tower),
            )
                .into_par_iter()
                .enumerate()
                .map(|(t, (draw, delivered, demand, supply, fill, scratch, foot, built))| {
                    let kernel = &travel[t];
                    let lobby = ext_lobby[t];
                    fill.copy_from_slice(delivered);
                    kernel.apply(fill, scratch, built, nsu);
                    let mut out = TowerOut::default();
                    for i in 0..per_tower {
                        let mut traffic = 0.0;
                        for s in 0..NS {
                            let j = i * NS + s;
                            let filled = if supply[j] > 0.0 { (fill[j] / (supply[j] + eps)).min(1.0) } else { 0.0 };
                            fill[j] = filled;
                            traffic += demand[j];
                            out.demand[s] += draw[j] as f64;
                            out.served[s] += (draw[j] * filled) as f64;
                            if i < nsu && built[i] > 0.0 {
                                out.ext_served[s] += (lobby[s] * filled) as f64;
                            }
                        }
                        foot[i] = traffic;
                    }
                    out
                })
                .collect_into_vec(&mut tower_out);
        }
        // Remote clients are served in proportion to the same deliverable capacity.
        for (t, out) in tower_out.iter_mut().enumerate() {
            for s in 0..NS {
                let reach = self.remote_reach[t][s];
                let want = self.remote_demand[t][s];
                let filled = if reach > 0.0 { (self.ws.remote_sold[t][s] / (reach + eps)).min(1.0) } else { 0.0 };
                out.demand[s] += want as f64;
                out.served[s] += (want * filled) as f64;
                out.ext_served[s] += (want * filled) as f64;
            }
        }
        // Workspace guests spend their own money, earned outside the city.
        for (j, want) in guest_needs {
            tower_out[j / chunk].ext_served[j % NS] += (want * self.fill[j]) as f64;
        }
        self.ws.tower_out = tower_out;
    }

    /// Demand share per unit of capacity that a newcomer of `sector` with `capacity`
    /// would win at `suite`, counting the competition it would itself add and the
    /// competitors already fitting out nearby.
    pub(crate) fn entrant_load(&self, suite: usize, sector: usize, capacity: f32) -> f32 {
        let eps = self.cfg.market.epsilon_unserved;
        let nsu = self.suites_per_floor;
        let (t, f, x) = self.coords(suite);
        let k = &self.travel[t];
        let term = |ff: usize, xx: Option<usize>, w: f32| -> f32 {
            let Some(xx) = xx.filter(|&xx| xx < nsu) else {
                return 0.0;
            };
            let j = self.idx(t, ff, xx) * NS + sector;
            let want = self.demand_raw[j];
            if want > 0.0 { w * want / (self.sector_supply[j] + self.planned_supply[j] + w * capacity + eps) } else { 0.0 }
        };
        let mut local = 0.0;
        for ff in 0..k.floors {
            // Upper floors with nobody on them have no customers.
            if !k.floor_in_reach(sector, f, ff) || (ff > 0 && self.floor_occupied[t * self.floors + ff] + self.floor_shared[t * self.floors + ff] == 0) {
                continue;
            }
            // Same floor: distances from here. Other floors: distances from the core.
            // Left and right are paired before being added, so a mirrored floor sums identically.
            let (centre, through) = if ff == f { (x, 1.0) } else { (k.core, k.climb[f.abs_diff(ff)][sector] * k.hop[x.abs_diff(k.core)][sector]) };
            let mut row = term(ff, Some(centre), through);
            for d in 1..nsu {
                let w = through * k.hop[d][sector];
                row += term(ff, centre.checked_sub(d), w) + term(ff, Some(centre + d), w);
            }
            local += row;
        }
        let prestige = self.prestige(sector, f);
        let rivals = self.remote_reach[t][sector] + self.remote_planned[t][sector];
        local + prestige * self.remote_demand[t][sector] / (rivals + capacity * prestige + eps)
    }

    /// Capacity and daily fixed costs of a new business of `sector` in the office at `v`.
    pub fn opening_plan(&self, v: usize, sector: usize, rent: f32) -> (f32, f32) {
        let c = &self.cfg.sectors;
        let bays = self.property.bays[v] as f32;
        let heads = c.startup_headcount[sector] as f32 * bays;
        let capacity = heads * c.output_per_head[sector] * self.productive_share(v, sector) * self.suitability(v, sector);
        let mut fixed_cost = rent + heads * (c.wage[sector] + c.running_costs[sector]) + c.overhead[sector] * bays;
        for k in 0..NS {
            if !c.household_paid[k] {
                fixed_cost += heads * self.cfg.needs.matrix[sector][k];
            }
        }
        (capacity, fixed_cost)
    }

    /// What is left of a credit of sales once the goods, spoilage included, are paid for.
    fn keeps(&self, sector: usize) -> f32 {
        let c = &self.cfg.sectors;
        1.0 - c.cogs_share[sector] * (1.0 + c.spoilage[sector] * c.stock_days[sector])
    }

    /// A business plan for the first year: the money it takes to open in the office at `v`
    /// and never run out, with some days of costs in hand at the worst point. It counts
    /// the weeks of building work, the slow start while people find the place, the owner
    /// taking a living out of any profit, and the usual run of surprise bills,
    /// with trade somewhat below what they expect. `prudence` says how much of the
    /// configured cushion and shortfall this founder allows for: 1 is what a bank would like
    /// to see. `None` if the
    /// business would not pay even once established.
    pub fn first_year_plan(&self, v: usize, sector: usize, terms: &Terms, prudence: f32) -> Option<Money> {
        let (c, f) = (&self.cfg.sectors, &self.cfg.firm);
        let rent = credits(terms.rent) as f32;
        let (capacity, fixed) = self.opening_plan(v, sector, rent);
        let load = (self.entrant_load(v, sector, capacity) * (1.0 - self.cfg.birth.stress * prudence).max(0.0)).min(1.0);
        let keeps = self.keeps(sector);
        let surprises = f.shock_chance * f.shock_days * c.risk[sector] * fixed;
        if capacity * load * keeps <= fixed + surprises {
            return None;
        }
        let bays = self.property.bays[v] as f32;
        let (builders, stock) = self.setup_costs(v, Sector::from_idx(sector));
        let opens = c.fitout_days[sector] as f32 * self.fitout_left(v, Sector::from_idx(sector));
        const STEP: u32 = 5;
        let (mut cash, mut low) = (0.0f32, 0.0f32);
        for day in (0..365).step_by(STEP as usize) {
            let rent_now = if day < terms.free_days { 0.0 } else { rent };
            let profit = if (day as f32) < opens {
                -rent_now - c.overhead[sector] * bays
            } else {
                capacity * load.min(self.brand((day as f32 - opens) as u32)) * keeps - (fixed - rent + rent_now) - surprises
            };
            cash += STEP as f32 * if profit > 0.0 { profit * Traits::BASELINE.savings_rate } else { profit };
            low = low.min(cash);
        }
        let need = builders + stock + self.deposit(terms) + cents((self.cfg.birth.first_year_cushion.max(0.0) * prudence * fixed - low) as f64);
        Some(need.max(self.seed_money(sector, bays as usize) + self.deposit(terms)))
    }

    /// The most investors will put into one startup.
    pub fn backing_limit(&self, v: usize, sector: usize, terms: &Terms) -> Money {
        (self.seed_money(sector, self.bays_of(v)) as f64 * self.cfg.birth.max_backing as f64) as Money + self.deposit(terms)
    }

    /// Is anybody nearby short of what `sector` sells, enough to fill the office at `v`?
    pub fn in_demand(&self, v: usize, sector: usize) -> bool {
        let j = v * NS + sector;
        let t = self.coords(v).0;
        let local = (self.sector_demand[j] - self.sector_supply[j] - self.planned_supply[j]).max(0.0);
        let remote = (self.remote_demand[t][sector] - self.remote_reach[t][sector] - self.remote_planned[t][sector]).max(0.0);
        let stigma = 1.0 + self.cfg.birth.stigma_penalty * self.stigma[v];
        local + remote > self.cfg.sectors.birth_threshold[sector] * stigma * self.property.bays[v] as f32
    }

    /// What a new business of `sector` could expect to make per day in the office at `v`,
    /// paying a given rent, once people know it is there.
    pub fn expected_margin(&self, v: usize, sector: usize, rent: f32) -> f32 {
        let (capacity, fixed_cost) = self.opening_plan(v, sector, rent);
        let load = self.entrant_load(v, sector, capacity).min(1.0);
        capacity * load * self.keeps(sector) - fixed_cost
    }

    // ------------------------------------------------------------------
    // Phase 2: market sense & intent generation (read-only on the world)
    // ------------------------------------------------------------------
    fn phase2_sense(&mut self) {
        let (nf, nsu) = (self.floors, self.suites_per_floor);
        let n = self.pop.len();
        let mut senses = std::mem::take(&mut self.ws.senses);
        let mut intents = std::mem::take(&mut self.ws.intents);
        let mut spawn_intents = std::mem::take(&mut self.ws.spawn_intents);

        // 2a. Each firm's obligations and its claim on its sector's sales pool.
        {
            let world = &*self;
            let cfg = &world.cfg;
            (0..n)
                .into_par_iter()
                .with_min_len(512)
                .map(|i| {
                    let pop = &world.pop;
                    let v = pop.suite_idx[i] as usize;
                    let a = pop.sector[i].idx();
                    let h = pop.headcount[i] as f32;
                    let cost_mult = 1.0 / pop.efficiency[i];
                    // Rent is owed from the day the lease is signed; the lights are on from then too.
                    let mut sense = Sense {
                        weight: pop.supply[i] as f64 * pop.load_factor[i].min(1.0) as f64,
                        rent: world.rent_today(i),
                        payroll: cents((h * cfg.sectors.wage[a] * pop.capacity_factor[i] * cost_mult) as f64),
                        overhead: cents((cost_mult * (cfg.sectors.overhead[a] * world.bays_of(v) as f32 + h * cfg.sectors.running_costs[a])) as f64),
                        ..Sense::default()
                    };
                    let (mut wanted, mut got_total) = (0.0f32, 0.0f32);
                    for s in 0..NS {
                        let want = h * cfg.needs.matrix[a][s];
                        if want <= 0.0 {
                            continue;
                        }
                        let got = want * world.fill[v * NS + s];
                        if cfg.sectors.household_paid[s] {
                            sense.household[s] = cents(got as f64);
                        } else {
                            sense.b2b[s] = cents(got as f64);
                            wanted += want;
                            got_total += got;
                        }
                    }
                    sense.input_fill = if wanted > 0.0 { (got_total / wanted).clamp(0.0, 1.0) } else { 1.0 };
                    sense
                })
                .collect_into_vec(&mut senses);
        }

        // Deterministic reduction: sector pools and totals, in firm order.
        let mut pools = self.ledger.clearing;
        let mut weights = [0.0f64; NS];
        let mut household = [0 as Money; NS];
        let (mut payday_total, mut overhead_total) = (0 as Money, 0 as Money);
        for (i, s) in senses.iter().enumerate() {
            weights[self.pop.sector[i].idx()] += s.weight;
            if self.is_payday(i) {
                payday_total += self.pop.payroll_due[i] + s.payroll;
            }
            overhead_total += s.overhead;
            for k in 0..NS {
                pools[k] += s.b2b[k];
                household[k] += s.household[k];
            }
        }
        // Households can only spend what they hold plus the wages paid out today.
        let wallet = self.ledger.households + payday_total;
        let wanted: Money = household.iter().sum();
        if wanted > wallet {
            let scale = (wallet.max(0) as f64 / wanted as f64) * (1.0 - 1e-12);
            household = [0; NS];
            for s in &senses {
                for k in 0..NS {
                    household[k] += (s.household[k] as f64 * scale).floor() as Money;
                }
            }
        }
        let mut ext_paid = [0 as Money; NS];
        for out in &self.ws.tower_out {
            for k in 0..NS {
                ext_paid[k] += cents(out.ext_served[k]);
            }
        }
        for k in 0..NS {
            pools[k] += household[k] + ext_paid[k];
        }

        self.ws.vacancies.clear();
        for v in 0..self.total_suites() {
            if self.lettable(v) {
                self.ws.vacancies.push(v as u32);
            }
        }

        // 2b. Rationed revenue, profit, staffing and relocation intent per firm.
        {
            let world = &*self;
            let cfg = &world.cfg;
            let senses = &senses;
            (0..n)
                .into_par_iter()
                .with_min_len(512)
                .map(|i| {
                    let pop = &world.pop;
                    let s = &senses[i];
                    let v = pop.suite_idx[i] as usize;
                    let a = pop.sector[i].idx();
                    let revenue = if weights[a] > 0.0 {
                        (pools[a] as f64 * (s.weight / weights[a]) * (1.0 - 1e-9)).floor() as Money
                    } else {
                        0
                    };
                    let trading = pop.is_trading(i);
                    let price = cfg.sectors.cogs_share[a] as f64;

                    // Rent and wages run up every day but are only paid on their due dates.
                    let mut rent_due = pop.rent_due[i] + s.rent;
                    let mut payroll_due = pop.payroll_due[i] + s.payroll;
                    let rent_day = world.is_rent_day(i);
                    let payday = world.is_payday(i);
                    let rent_paid = if rent_day { std::mem::take(&mut rent_due) } else { 0 };
                    let wages_paid = if payday { std::mem::take(&mut payroll_due) } else { 0 };
                    let burn = s.rent + s.payroll + s.overhead;

                    // Goods used up today, then what spoiled overnight.
                    let sold = ((revenue as f64 * price).round() as Money).min(pop.inventory[i]);
                    let spoilage = if trading { cfg.sectors.spoilage[a] as f64 } else { 0.0 }; // stock is delivered on opening day
                    let spoiled = ((pop.inventory[i] - sold) as f64 * spoilage).floor() as Money;
                    let mut inventory = pop.inventory[i] - sold - spoiled;

                    // Something breaks, leaks or gets litigated.
                    let key = world.suite_key[v];
                    let shock = if cfg.firm.shock_chance > 0.0 && rng::unit(world.seed, world.tick, key, Stream::Shock) < cfg.firm.shock_chance {
                        // Mostly small, now and then ruinous: 1 on average, and one in 25 above 2.5.
                        let u = (rng::philox2(world.seed, world.tick, key, Stream::Shock as u64).1 >> 40) as f64 / (1u64 << 24) as f64;
                        let size = (0.5 / (1.0 - u).sqrt()).min(6.0);
                        // A firm with no slack breaks harder.
                        let brittle = pop.efficiency[i].powf(cfg.evolution.brittleness) as f64;
                        (burn as f64 * (cfg.firm.shock_days * cfg.sectors.risk[a]) as f64 * size * brittle).round() as Money
                    } else {
                        0
                    };

                    let b2b: Money = s.b2b.iter().sum();
                    let profit = revenue - sold - spoiled - burn - b2b - shock;
                    let mut new_cash = pop.cash_reserve[i] + revenue - s.overhead - b2b - shock - rent_paid - wages_paid;
                    let bankrupt = new_cash < 0;

                    // What is left after setting aside the wages and rent already owed pays
                    // for restocking first, then the owner, then the investors.
                    let load = pop.load_factor[i];
                    let mut free = (new_cash - rent_due - payroll_due).max(0);
                    let (mut restock, mut draw, mut dividend) = (0, 0, 0);
                    // In the early years the owner takes nothing out, and hires nobody, until
                    // the cushion their plan promised is in the bank.
                    let young = pop.days_open[i] < cfg.firm.careful_days;
                    let cushion = if young { (burn as f64 * cfg.birth.first_year_cushion.max(0.0) as f64) as Money } else { 0 };
                    if trading && !bankrupt {
                        let expected = pop.labour[i] as f64 * (1.1 * load).clamp(0.3, 1.0) as f64;
                        let target = cents(expected * price * cfg.sectors.stock_days[a] as f64);
                        restock = (target - inventory).clamp(0, free);
                        free -= restock;
                        inventory += restock;
                        if profit > 0 {
                            draw = ((profit as f64 * (1.0 - pop.savings_rate[i] as f64)).floor() as Money).min((free - cushion).max(0));
                            free -= draw;
                        }
                        let target = (burn as f64 * cfg.firm.reserve_days as f64).round() as Money;
                        if free > target {
                            dividend = ((free - target) as f64 * cfg.finance.dividend_rate).floor() as Money;
                            free -= dividend;
                        }
                    }
                    new_cash -= restock + draw + dividend;
                    let cash_delta = new_cash - pop.cash_reserve[i];

                    // Staffing is reviewed each payday and follows the load factor: turning
                    // customers away means hire (if there are savings to carry the wages),
                    // idle capacity means lay off.
                    let h = pop.headcount[i];
                    let room = world.room(v);
                    let step = ((h as f32 * cfg.firm.growth_step * pop.boldness[i]).round() as u16).max(1);
                    let new_headcount = if !trading {
                        if pop.opens_in[i] == 1 { cfg.sectors.startup_headcount[a] * world.bays_of(v) as u16 } else { 0 }
                    } else if payday
                        && load > cfg.firm.hire_utilization
                        && pop.supply[i] >= 0.98 * pop.labour[i]
                        && h < room
                        && pop.profit_avg[i] > 0.0
                        && free as f64 > (burn as f64 * cfg.firm.hire_reserve_days as f64 / pop.boldness[i] as f64).max(cushion as f64)
                    {
                        (h + step).min(room)
                    } else if payday && load < cfg.firm.fire_utilization && h > 1 {
                        h.saturating_sub(step).max(1)
                    } else {
                        h
                    };

                    // Priced out, or out of desks? View a few vacant offices around the city.
                    let mut relocate_target = NO_TARGET;
                    let mut relocate_gain = 0.0f32;
                    let leaving = world.break_fee(i);
                    let rent_now = credits(pop.lease[i].rent) as f32;
                    let revenue_now = credits(revenue) as f32;
                    let priced_out = rent_now > pop.rent_tolerance[i] * revenue_now;
                    let outgrown = h >= room && load > cfg.firm.hire_utilization && pop.profit_avg[i] > 0.0;
                    if cfg.firm.relocation
                        && !bankrupt
                        && rent_day
                        && pop.days_open[i] >= cfg.firm.relocate_min_age
                        && (priced_out || outgrown)
                        && new_cash > cents(2.0 * cfg.firm.moving_cost as f64) + leaving
                        && !world.ws.vacancies.is_empty()
                    {
                        let vacancies = &world.ws.vacancies;
                        let per_weight = if weights[a] > 0.0 { credits(pools[a]) / weights[a] } else { 1.0 } as f32;
                        let need_gain = (cfg.firm.moving_cost + credits(leaving) as f32) / cfg.firm.relocate_payback_days;
                        let here = world.suitability(v, a) * world.productive_share(v, a);
                        // What a sale leaves after goods, and what the extra staff behind it cost.
                        let keeps = 1.0 - cfg.sectors.cogs_share[a];
                        let wages = (cfg.sectors.wage[a] + cfg.sectors.running_costs[a]) / cfg.sectors.output_per_head[a].max(0.01);
                        for c in 0..cfg.firm.relocate_candidates as u64 {
                            let hash = rng::philox2(world.seed, world.tick, pop.uid[i], Stream::Relocate as u64 + 16 * c).0;
                            let cand = vacancies[(hash % vacancies.len() as u64) as usize] as usize;
                            let there = world.room(cand);
                            if there < h || (outgrown && !priced_out && there <= room) {
                                continue;
                            }
                            let slot = cand / nsu;
                            let (tower, f) = (slot / nf, slot % nf);
                            if f > 0 && world.elevator_load[slot] >= cfg.birth.max_elevator_load {
                                continue;
                            }
                            let same_staff = pop.supply[i] * world.suitability(cand, a) * world.productive_share(cand, a) / here;
                            let load_there = world.capture[cand * NS + a] + world.prestige(a, f) * world.remote_capture[tower][a];
                            let growth = if outgrown { (there as f32 / h.max(1) as f32).min(2.0) } else { 1.0 };
                            let sales = same_staff * load_there.min(growth);
                            let extra_wages = (sales - same_staff).max(0.0) * wages;
                            let gain = (sales * per_weight - revenue_now) * keeps - extra_wages - (world.office_rent(cand) - rent_now);
                            if gain > need_gain && gain > relocate_gain {
                                relocate_gain = gain;
                                relocate_target = cand as u32;
                            }
                        }
                    }

                    OperateIntent {
                        id: i as u32,
                        revenue,
                        cash_delta,
                        bankrupt,
                        new_headcount,
                        relocate_target,
                        relocate_gain,
                        dividend,
                        draw,
                        profit,
                        rent_paid,
                        wages_paid,
                        rent_due,
                        payroll_due,
                        burn,
                        restock,
                        cogs: sold + spoiled,
                        inventory,
                        shock,
                    }
                })
                .collect_into_vec(&mut intents);
        }

        // Built vacant suites: U_s(v) = max(0, (W*D_s)(v) - (W*C_s)(v)), plus the tower's
        // unserved remote clients. Capacity still on its way counts as supply.
        {
            let world = &*self;
            let cfg = &world.cfg;
            let per_tower: Vec<Vec<SpawnIntent>> = (0..world.num_towers)
                .into_par_iter()
                .map(|t| {
                    let mut out = Vec::new();
                    if cfg.birth.founding_rate <= 0.0 {
                        return out;
                    }
                    let mut remote_unmet = [0.0f32; NS];
                    for s in 0..NS {
                        remote_unmet[s] = (world.remote_demand[t][s] - world.remote_reach[t][s] - world.remote_planned[t][s]).max(0.0);
                    }
                    for f in 0..nf {
                        let slot = t * nf + f;
                        if world.floor_built[slot] == world.floor_occupied[slot] {
                            continue; // nothing vacant here
                        }
                        // Infrastructure headroom: ElevatorLoad(v) < MaxLoad.
                        if f > 0 && world.elevator_load[slot] >= cfg.birth.max_elevator_load {
                            continue;
                        }
                        for x in 0..nsu {
                            let v = slot * nsu + x;
                            // The player's offices are let by choosing an applicant.
                            if !world.lettable(v) || world.controls(v) {
                                continue;
                            }
                            // A bigger office starts with more staff, so it needs a bigger gap to fill.
                            let bays = world.property.bays[v] as f32;
                            // Demand threshold: U_s(v) > theta_birth(s), for any sector.
                            let stigma = (1.0 + cfg.birth.stigma_penalty * world.stigma[v]) * bays;
                            let mut unmet = [0.0f32; NS];
                            let mut any = false;
                            for s in 0..NS {
                                let j = v * NS + s;
                                let local = (world.sector_demand[j] - world.sector_supply[j] - world.planned_supply[j]).max(0.0);
                                unmet[s] = local + remote_unmet[s];
                                any |= unmet[s] > cfg.sectors.birth_threshold[s] * stigma;
                            }
                            if !any {
                                continue;
                            }
                            // A founder has to actually show up.
                            if cfg.birth.founding_rate < 1.0
                                && rng::unit(world.seed, world.tick, world.suite_key[v], Stream::Founding) >= cfg.birth.founding_rate
                            {
                                continue;
                            }
                            // Economic viability: ExpectedRev - COGS - Rent - BasePayroll > MinMargin.
                            // People start the business they know, not whichever pays best in this
                            // office. Trades short of supply attract more of them, so the trades
                            // are tried in a random order weighted by the gap in the market.
                            // Some founders plan for a bad year; some barely plan at all.
                            let prudence = cfg.birth.least_prudence + rng::unit(world.seed, world.tick, world.suite_key[v], Stream::Prudence);
                            let rent = world.office_rent(v);
                            let mut options = [(f32::INFINITY, 0usize, 0.0f32, 0.0f32, 0.0f32); NS]; // (order, sector, capacity, fixed, score)
                            for s in 0..NS {
                                let score = unmet[s] / (cfg.sectors.birth_threshold[s] * stigma);
                                if score <= 1.0 {
                                    continue;
                                }
                                let (capacity, fixed_cost) = world.opening_plan(v, s, rent);
                                if capacity * world.keeps(s) - fixed_cost <= cfg.birth.min_margin {
                                    continue; // would not pay even with every hour sold
                                }
                                let draw = (rng::philox2(world.seed, world.tick, world.suite_key[v], Stream::Founding as u64 + 16 * (1 + s as u64)).0 >> 40) as f32 / (1u64 << 24) as f32;
                                let order = -draw.max(1e-9).ln() / score.min(5.0);
                                options[s] = (order, s, capacity, fixed_cost, score);
                            }
                            options.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                            let mut best: Option<(usize, f32, f32, Money)> = None; // (sector, margin, score, capital)
                            for (order, s, capacity, fixed_cost, score) in options {
                                if order == f32::INFINITY {
                                    break;
                                }
                                let sales = capacity * world.entrant_load(v, s, capacity).min(1.0);
                                let margin = sales * world.keeps(s) - fixed_cost;
                                if margin <= cfg.birth.min_margin {
                                    continue;
                                }
                                let terms = world.standard_terms(v, s);
                                let capital = if cfg.birth.first_year_cushion <= -1.0e4 {
                                    Some(world.founding_capital(v, s))
                                } else {
                                    world.first_year_plan(v, s, &terms, prudence).filter(|&c| c <= world.backing_limit(v, s, &terms))
                                };
                                if let Some(capital) = capital {
                                    best = Some((s, margin, score, capital));
                                    break;
                                }
                            }
                            let Some((s, margin, score, capital)) = best else {
                                continue;
                            };
                            out.push(SpawnIntent {
                                target_suite: v as u32,
                                sector: Sector::from_idx(s),
                                bays: world.property.bays[v],
                                unmet_score: score,
                                unmet: unmet[s],
                                projected_margin: margin,
                                capital,
                                tie_break_hash: rng::philox_hash(world.seed, world.tick, world.suite_key[v], Stream::TieBreak),
                            });
                        }
                    }
                    out
                })
                .collect();
            spawn_intents.clear();
            for list in per_tower {
                spawn_intents.extend(list);
            }
        }

        let ws = &mut self.ws;
        ws.senses = senses;
        ws.intents = intents;
        ws.spawn_intents = spawn_intents;
        ws.pools = pools;
        ws.weights = weights;
        ws.ext_paid = ext_paid;
        ws.household_paid = household;
        ws.overhead_total = overhead_total;
    }

    // ------------------------------------------------------------------
    // Phase 3: contested lease auction & greedy spawn suppression
    // ------------------------------------------------------------------
    fn phase3_auction(&mut self) {
        let n_suites = self.total_suites();
        let stamp = self.tick + 1;
        let mut ws = std::mem::take(&mut self.ws);
        ws.claim_stamp.resize(n_suites, 0);
        ws.pending_remote.clear();
        ws.pending_remote.resize(self.num_towers, [0.0; NS]);

        // Existing tenants get first call on vacant space: best improvement wins a contested suite.
        ws.reloc_bids.clear();
        for it in &ws.intents {
            if it.relocate_target != NO_TARGET && !it.bankrupt {
                ws.reloc_bids.push((it.relocate_gain, self.pop.uid[it.id as usize], it.id, it.relocate_target));
            }
        }
        ws.reloc_bids.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        ws.accepted_relocs.clear();
        for &(_, _, id, target) in &ws.reloc_bids {
            if ws.claim_stamp[target as usize] != stamp {
                ws.claim_stamp[target as usize] = stamp;
                ws.accepted_relocs.push((id, target));
            }
        }

        // Many neighbouring vacant suites see the same unmet-demand peak. Accept them
        // best-first and let each accepted startup shade the demand its neighbours saw,
        // so one peak founds one business instead of a boom-bust cluster.
        ws.spawn_intents.par_sort_unstable_by(|a, b| {
            b.projected_margin
                .total_cmp(&a.projected_margin)
                .then(b.unmet_score.total_cmp(&a.unmet_score))
                .then(a.tie_break_hash.cmp(&b.tie_break_hash))
                .then(a.target_suite.cmp(&b.target_suite))
        });
        ws.accepted_spawns.clear();
        let mut venture = self.ledger.vc_pool;
        for it in &ws.spawn_intents {
            let v = it.target_suite as usize;
            let s = it.sector.idx();
            if ws.claim_stamp[v] == stamp {
                continue;
            }
            let seed_capital = it.capital;
            if venture < seed_capital {
                continue;
            }
            let threshold = self.cfg.sectors.birth_threshold[s] * it.bays as f32 * (1.0 + self.cfg.birth.stigma_penalty * self.stigma[v]);
            let (tower, f, x) = self.coords(v);
            let mut pending = ws.pending_remote[tower][s];
            for other in &ws.accepted_spawns {
                let (t2, f2, x2) = self.coords(other.target_suite as usize);
                if t2 == tower && other.sector == it.sector {
                    pending += self.mature_capacity(s) * other.bays as f32 * self.travel[tower].weight(s, (f, x), (f2, x2));
                }
            }
            if it.unmet - pending <= threshold {
                continue;
            }
            venture -= seed_capital;
            ws.claim_stamp[v] = stamp;
            ws.accepted_spawns.push(*it);

            if self.remote_demand[tower][s] > 0.0 {
                ws.pending_remote[tower][s] += self.mature_capacity(s) * it.bays as f32;
            }
        }
        self.ws = ws;
    }

    fn mature_capacity(&self, sector: usize) -> f32 {
        self.cfg.sectors.startup_headcount[sector] as f32 * self.cfg.sectors.output_per_head[sector]
    }

    /// Does firm `i` pay its rent at the end of today?
    fn is_rent_day(&self, i: usize) -> bool {
        (self.pop.lease_days[i] + 1) % self.cfg.firm.rent_every == 0
    }

    /// Does firm `i` pay its staff at the end of today?
    fn is_payday(&self, i: usize) -> bool {
        self.pop.is_trading(i) && (self.pop.days_open[i] + 1) % self.cfg.firm.payday_every == 0
    }

    // ------------------------------------------------------------------
    // Phase 4: state commit & O(1) swap_remove compaction
    // ------------------------------------------------------------------
    fn phase4_commit(&mut self) {
        let mut ws = std::mem::take(&mut self.ws);
        ws.accepted_spawns.retain(|it| !self.shop_around(it));
        let mut stats = TickStats { tick: self.tick + 1, macro_multiplier: self.macro_multiplier(), ..TickStats::default() };

        // Money that moved this tick, account by account.
        self.ledger.external_out += ws.overhead_total;
        for k in 0..NS {
            self.ledger.households -= ws.household_paid[k];
            self.ledger.external_in += ws.ext_paid[k];
            stats.external_sales += ws.ext_paid[k];
        }

        // 1. Apply cash deltas, staffing and bookkeeping to every firm.
        let mut pool_paid_out = [0 as Money; NS];
        for (i, it) in ws.intents.iter().enumerate() {
            let pop = &mut self.pop;
            pop.cash_reserve[i] += it.cash_delta;
            pop.headcount[i] = it.new_headcount;
            pop.lease_days[i] += 1;
            if pop.opens_in[i] > 0 {
                pop.opens_in[i] -= 1;
                stats.openings += (pop.opens_in[i] == 0) as u32;
            } else {
                pop.days_open[i] += 1;
            }
            pop.rent_due[i] = it.rent_due;
            pop.payroll_due[i] = it.payroll_due;
            pop.burn[i] = it.burn;
            pop.inventory[i] = it.inventory;
            pop.profit_avg[i] += 0.1 * (credits(it.profit) as f32 - pop.profit_avg[i]);
            pop.input_fill[i] = ws.senses[i].input_fill;
            pop.last_revenue[i] = it.revenue;
            pop.last_profit[i] = it.profit;
            pool_paid_out[pop.sector[i].idx()] += it.revenue;
            self.ledger.vc_pool += it.dividend;
            stats.dividends += it.dividend;
            // Rent to the landlord, wages and the owner's draw to households, goods and
            // surprise bills to suppliers outside the city.
            let v = self.pop.suite_idx[i] as usize;
            if self.controls(v) {
                stats.player_rent += it.rent_paid;
            }
            self.pay_owner(v, it.rent_paid);
            self.ledger.households += it.wages_paid + it.draw;
            self.ledger.external_out += it.restock + it.shock;
            stats.rent_paid += it.rent_paid;
            stats.wages_paid += it.wages_paid;
            stats.owner_draw += it.draw;
            stats.goods_bought += it.restock;
            stats.goods_used += it.cogs;
            stats.shocks += it.shock;
        }
        for k in 0..NS {
            // Whatever the floor() split left over waits in clearing for next tick.
            self.ledger.clearing[k] = ws.pools[k] - pool_paid_out[k];
            stats.revenue[k] = pool_paid_out[k];
        }

        // Seed capital for accepted startups is committed before any write-offs.
        for it in &ws.accepted_spawns {
            self.ledger.vc_pool -= it.capital;
        }

        // Relocations (indices are still pre-compaction). The player decides who moves into
        // their offices, so there a tenant can only apply.
        for &(id, target) in &ws.accepted_relocs {
            let (i, target) = (id as usize, target as usize);
            if self.pop.cash_reserve[i] < 0 {
                continue;
            }
            if self.controls(target) {
                self.mover_applies(i, target);
            } else {
                let terms = self.standard_terms(target, self.pop.sector[i].idx());
                stats.relocations += self.move_firm(i, target, terms) as u32;
            }
        }

        // 2. Bankruptcies: write off the hole, then compact. Descending order means the
        //    row swapped in from the tail has always been dealt with already.
        for i in (0..ws.intents.len()).rev() {
            if self.pop.cash_reserve[i] >= 0 {
                continue;
            }
            let mut hole = -self.pop.cash_reserve[i];
            self.forfeit_deposit(i);
            // The landlord eats unpaid rent first, then the investors, then outside creditors.
            let v = self.pop.suite_idx[i] as usize;
            let owner = self.owner_account(v);
            let from_landlord = hole.min(ws.intents[i].rent_paid).min((*owner).max(0));
            *owner -= from_landlord;
            hole -= from_landlord;
            let from_venture = hole.min(self.ledger.vc_pool.max(0));
            self.ledger.vc_pool -= from_venture;
            hole -= from_venture;
            self.ledger.external_in += hole;
            stats.bad_debt += hole;
            self.pop.cash_reserve[i] = 0;

            let a = self.pop.sector[i].idx();
            stats.deaths[a] += 1;
            stats.death_age_sum[a] += self.pop.lease_days[i];
            stats.failed_in_fitout += !self.pop.is_trading(i) as u32;
            let bays = self.bays_of(v);
            self.stigma[v..v + bays].fill(1.0);
            self.remove_business(i);
        }

        // 3. Sign the accepted leases.
        for it in &ws.accepted_spawns {
            let v = it.target_suite as usize;
            let founder = self.founder_traits(v, it.sector);
            let terms = self.standard_terms(v, it.sector.idx());
            self.spawn(v, it.sector, it.capital, founder, terms, None);
            stats.births[it.sector.idx()] += 1;
        }

        // City-level flows.
        let fin = &self.cfg.finance;
        let leak = (self.ledger.households.max(0) as f64 * fin.household_leak).floor() as Money;
        self.ledger.households -= leak;
        self.ledger.external_out += leak;

        let recycle = ((stats.rent_paid as f64 * fin.landlord_vc_share).floor() as Money).min(self.ledger.landlord.max(0));
        self.ledger.landlord -= recycle;
        self.ledger.vc_pool += recycle;


        // Investors bank whatever the pool holds beyond twice its working cap.
        let cash_out = (self.ledger.vc_pool - 2 * cents(fin.vc_cap)).max(0);
        self.ledger.vc_pool -= cash_out;
        self.ledger.external_out += cash_out;

        let room = cents(fin.vc_cap) - self.ledger.vc_pool;
        // Investors are generous in a boom and hard to find in a recession.
        let inflow = cents(fin.vc_inflow * self.cycle.economy as f64).min(room).max(0);
        self.ledger.vc_pool += inflow;
        self.ledger.external_in += inflow;

        stats.desk_takings = self.workspace_day();
        stats.floors_foreclosed = self.property_day();
        self.lease_day(&mut stats);
        self.applicant_day();
        (stats.copied, stats.experiments) = self.learning_day();
        self.applicants_arrive();

        let decay = self.cfg.birth.stigma_decay;
        for s in &mut self.stigma {
            *s *= decay;
        }

        for out in &ws.tower_out {
            for k in 0..NS {
                stats.demand[k] += out.demand[k] as f32;
                stats.served[k] += out.served[k] as f32;
            }
        }

        self.tick += 1;
        self.cycle = self.history.cycle(&self.cfg.macro_cycle, self.tick);
        self.ws = ws;
        self.refresh_rent();
        stats.fill_from(self);
        self.stats = stats;
    }
}
