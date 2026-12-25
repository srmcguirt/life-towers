//! The project and the local economy together. The simulation runs the businesses around the
//! plot from the first day; when the village opens, its shops are let to businesses that were
//! founded, grew or moved in that simulation, and they pay, struggle and fail like any other.

use serde::{Deserialize, Serialize};

use super::owners::{Introduction, Side};
use super::partners::Who;
use super::plan::{Plan, Site};
use super::venture::{ShopDay, Stage, Venture};
use crate::city::{City, Project};
use crate::config::{NS, SimConfig};
use crate::history::Phase;
use crate::property::{Fit, Owner};
use crate::world::{Money, Sector, TowerWorld, cents, credits};

/// Shop units along each building.
pub const BAYS: usize = 8;
/// Buildings of the village come first in the simulation; the shops already in Deep Creek follow.
pub const VILLAGE: usize = 3;
const AROUND: usize = 2;
const FLOORS: usize = 2;
/// Money the simulation keeps in hand for the player's shops, in its own credits. What moves
/// above or below it is passed on to the project every day.
const FLOAT: f64 = 500_000.0;

/// Something to do to an empty shop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Work {
    Fit(Sector),
    Renovate,
    /// Knock it through into the next one.
    Join,
    Split,
}

#[derive(Serialize, Deserialize)]
pub struct Village {
    /// Which of the player's projects this is, from 0 in the order they began.
    pub number: u32,
    pub venture: Venture,
    pub world: TowerWorld,
    /// The project's place in its city, which the holding company looks after.
    pub spot: usize,
    /// Demand per trade at ordinary local support.
    demand: [f32; NS],
    /// What one person sells in a day, with ordinary training.
    skill: [f32; NS],
    /// People the small business center has found for an empty shop.
    pub owners: Option<Introduction>,
    pub(super) sides: Vec<Side>,
    /// The shop the college teaches in, and until when.
    pub(super) classes: Option<(usize, u32)>,
    phase: Phase,
    /// Days until the tenants who signed early move in. The simulation first has to work out
    /// who would shop in the new buildings.
    pub(super) moving_in: Option<u32>,
    /// Buildings that already had shops when the newest opened.
    old: usize,
}

impl Village {
    /// The player's project of this number, at its spot in the city. `economy` is the seed of the national economy, which
    /// all of them share.
    pub(super) fn new(number: u32, venture: Venture, spot: usize, economy: u64) -> Self {
        let mut cfg = settings(venture.site, venture.seed);
        cfg.macro_cycle.seed = Some(economy & 0x7fff_ffff);
        let (demand, skill) = (cfg.sectors.external_demand, cfg.sectors.output_per_head);
        let mut world = TowerWorld::settled_by(cfg, 900, venture.begun as u64);
        world.set_player_cash(cents(FLOAT));
        world.letting_agent = true;
        Village { number, spot, venture, phase: world.cycle.phase, world, demand, skill, owners: None, sides: Vec::new(), classes: None, moving_in: None, old: 0 }
    }

    /// Dollars in one of the simulation's credits today. Prices in the simulation stand still, so
    /// a credit is worth more dollars every year, as flats and homes are.
    fn credit(&self) -> f64 {
        self.venture.site.economy.credit * self.venture.rent_level()
    }

    /// An amount in the simulation's credits, in cents of a dollar.
    pub fn to_dollars(&self, m: Money) -> Money {
        super::usd(credits(m) * self.credit())
    }

    /// Yearly rent per square foot, in dollars, of a daily rent for `bays` units.
    pub fn per_foot(&self, rent: Money, bays: usize) -> f64 {
        credits(rent) * self.credit() * 365.0 / (bays as f64 * self.venture.site.shops.bay)
    }

    /// A day passes. [`super::Holding::step`] calls this, and tells the project once a month what its city is like.
    pub(super) fn step(&mut self) {
        let (was, stood) = (self.venture.stage, self.venture.plan.buildings as usize);
        self.world.step();
        self.collect();
        let net = self.world.ledger.player - cents(FLOAT);
        self.world.wire(-net);
        self.venture.swing = (self.world.cycle.mood as f64 / self.venture.site.swings.bottom).clamp(-1.6, 1.0);
        let phase = self.world.cycle.phase;
        if phase != std::mem::replace(&mut self.phase, phase) && self.venture.stage < Stage::Sold {
            match phase {
                Phase::Recession => self.venture.tell("The country is in recession. Shops will find it harder, homes will sell slowly, and banks will lend less. It usually takes a year or two to reach the bottom."),
                Phase::Boom => self.venture.tell("Business is booming. Prices are high, and so are interest rates. It will not last forever."),
                _ => {}
            }
        }
        let day = self.shop_day(net);
        self.venture.count_jobs(self.jobs());
        self.venture.step(day);
        if was < Stage::Open && self.venture.stage == Stage::Open {
            self.open(0);
        } else if was == Stage::Open && self.venture.plan.buildings as usize > stood {
            self.open(stood);
        }
        self.moving_in = match self.moving_in {
            Some(0) => {
                self.move_in();
                None
            }
            days => days.map(|d| d - 1),
        };
        if was == Stage::Open && self.venture.stage > Stage::Open {
            self.hand_over();
        }
        self.partners_day();
        self.managers_day();
    }

    /// The city has moved on by a month: more or fewer customers, and neighbors who sit in traffic.
    pub(super) fn hear(&mut self, city: &City) {
        self.venture.nuisance = city.nuisance(self.spot);
        let custom = city.custom(self.spot);
        // A village people like draws more custom.
        let warmth = 1.0 + 0.5 * (self.venture.warmth() as f32 - 1.0);
        let p = &self.venture.site.partners;
        // Events the Main Street group helps with draw a few more people than a market alone.
        let warmth = warmth * if self.venture.helps(Who::Street) && self.venture.day < self.venture.market { 1.0 + p.street.custom as f32 } else { 1.0 };
        let trained = if self.classes.is_some() { 1.0 + p.college.skill as f32 } else { 1.0 };
        let mut cfg = self.world.cfg.clone();
        cfg.sectors.output_per_head = self.skill.map(|s| s * trained);
        cfg.sectors.external_demand = std::array::from_fn(|s| self.demand[s] * warmth * custom[s] as f32);
        cfg.lease.applicant_rate = self.venture.site.economy.viewings * self.venture.pace() as f32;
        self.world.set_config(cfg);
        // Tenants bargain harder with a landlord who breaks promises.
        let ask = 1.0 - self.venture.rent_lost() as f32;
        for shop in self.shops() {
            let _ = self.world.set_ask(shop, ask);
        }
    }

    /// Fit out, renovate, join or split an empty shop. The project pays, and its owners add what
    /// it is short of.
    pub fn improve(&mut self, shop: usize, work: Work) -> Result<(), String> {
        let cost = self.improve_cost(shop, work).ok_or("nothing can be done there")?;
        self.venture.afford(self.to_dollars(cost)).map_err(|e| e.to_string())?;
        let w = &mut self.world;
        match work {
            Work::Fit(s) => w.fit_out(shop, Fit::For(s)),
            Work::Renovate => w.renovate(shop),
            Work::Join => w.combine(shop),
            Work::Split => w.split(shop),
        }
        .map(drop)
        .map_err(|e| e.to_string())
    }

    /// What that costs, in the simulation's credits, if it can be done at all.
    pub fn improve_cost(&self, shop: usize, work: Work) -> Option<Money> {
        let w = &self.world;
        if !w.is_mine(shop) || !w.lettable(shop) {
            return None;
        }
        match work {
            Work::Fit(s) => (w.property.fit[shop] != Fit::For(s)).then(|| w.fit_cost(shop, Fit::For(s))),
            Work::Renovate => (w.property.condition[shop] < 0.9).then(|| w.renovate_cost(shop)),
            Work::Join => w.can_combine(shop).ok().map(|(a, b)| w.wall_cost(w.bays_of(a) + w.bays_of(b))),
            Work::Split => (w.bays_of(shop) > 1).then(|| w.wall_cost(w.bays_of(shop))),
        }
    }

    /// Shop units around the village that belong to others, and how many of them are let.
    pub fn nearby(&self) -> (usize, usize) {
        let w = &self.world;
        let units = (VILLAGE..VILLAGE + AROUND).flat_map(|b| (0..FLOORS * BAYS).map(move |k| (b, k / BAYS, k % BAYS)));
        units.fold((0, 0), |(all, let_), (b, f, x)| (all + 1, let_ + w.business_at(w.anchor_of(w.idx(b, f, x))).is_some() as usize))
    }

    /// Every shop of the village, by its first unit, building by building.
    pub fn shops(&self) -> Vec<usize> {
        let (w, plan) = (&self.world, self.venture.plan);
        let mut out = Vec::new();
        for b in 0..plan.buildings {
            for f in 0..plan.letting_floors(b) as usize {
                out.extend((0..BAYS).map(|x| w.idx(b as usize, f, x)).filter(|&v| w.is_mine(v) && w.anchor_of(v) == v));
            }
        }
        out
    }

    pub fn sell(&mut self) -> Result<(), super::venture::Refusal> {
        self.venture.sell()?;
        self.hand_over();
        Ok(())
    }

    /// What the city sees of the project: homes with people in them and shops that are let.
    pub(super) fn project(&self) -> Project {
        let v = &self.venture;
        if v.opened.is_none() {
            return Project::default();
        }
        // After a sale or a loss the buildings stay, and so do the people.
        let let_floors = (0..VILLAGE).flat_map(|t| (0..FLOORS).map(move |f| t * self.world.floors + f)).map(|slot| self.world.floor_occupied[slot] as f64);
        Project { households: v.flats_let + v.homes_sold, shops: let_floors.sum::<f64>() * v.site.shops.bay }
    }

    /// Give the project to the bank and walk away.
    pub fn give_up(&mut self) -> Result<(), super::venture::Refusal> {
        self.venture.give_up()?;
        self.hand_over();
        Ok(())
    }

    fn shop_day(&self, net: Money) -> ShopDay {
        let p = self.world.portfolio();
        ShopDay { net: self.to_dollars(net), rent: super::usd(p.rent_per_day * self.credit()), let_bays: p.let_suites, bays: p.suites }
    }

    /// The builders leave, and the shops from building `old` on can be let.
    fn open(&mut self, old: usize) {
        (self.old, self.moving_in) = (old, Some(2));
        let plan: Plan = self.venture.plan;
        let w = &mut self.world;
        // The project has paid for all of this already.
        let was = std::mem::replace(&mut w.sandbox, true);
        for t in old..plan.buildings as usize {
            for f in 0..plan.letting_floors(t as u32) as usize {
                w.build_floor(t, f).expect("the village's buildings are empty plots until it opens");
                // Two larger units on every floor.
                for x in [2, 6] {
                    let _ = w.combine(w.idx(t, f, x));
                }
            }
        }
        w.sandbox = was;
        let net = w.ledger.player - cents(FLOAT);
        w.wire(-net);
        self.venture.shops = self.shop_day(0);
    }

    /// The first tenants, signed while it was still a building site, move in.
    fn move_in(&mut self) {
        if self.venture.stage != Stage::Open {
            return;
        }
        let plan: Plan = self.venture.plan;
        let w = &mut self.world;
        let was = std::mem::replace(&mut w.sandbox, true);
        let mut offices = Vec::new();
        for t in self.old..plan.buildings as usize {
            for f in 0..plan.letting_floors(t as u32) as usize {
                offices.extend((0..BAYS).map(|x| (f, x, w.idx(t, f, x))).filter(|o| w.property.bays[o.2] > 0));
            }
        }
        // Ground floors first, corners first.
        offices.sort_by_key(|&(f, x, _)| (f, (x * 2).abs_diff(BAYS - 1) < 5, x));
        let total: usize = offices.iter().map(|o| w.bays_of(o.2)).sum();
        let mut left = (self.venture.prelet * total as f64).round() as usize;
        let mut taken = [0; NS];
        for (_, _, v) in offices {
            if left == 0 {
                break;
            }
            if w.business_at(v).is_some() {
                continue;
            }
            let rent = w.market_rent(v);
            // The best prospects, but not the same trade over and over.
            let promise = |s: usize| w.expected_margin(v, s, rent) / (1 + taken[s]) as f32;
            let best = (0..NS).filter(|&s| w.in_demand(v, s)).max_by(|&a, &b| promise(a).total_cmp(&promise(b)));
            let Some(s) = best else { continue };
            if w.seed_business(v, Sector::from_idx(s)).is_ok() {
                taken[s] += 1;
                left = left.saturating_sub(w.bays_of(v));
            }
        }
        w.sandbox = was;
        let net = w.ledger.player - cents(FLOAT);
        w.wire(-net);
        self.venture.shops = self.shop_day(0);
    }

    /// Somebody else owns the shops now; the tenants stay.
    fn hand_over(&mut self) {
        let nsu = self.world.suites_per_floor;
        for slot in 0..VILLAGE * FLOORS {
            if self.world.property.floor_owner[slot] == Owner::Player {
                self.world.property.floor_owner[slot] = Owner::Market;
                self.world.let_go(slot * nsu..(slot + 1) * nsu);
            }
        }
    }
}

/// The calibrated city, cut down to the shops of Deep Creek and with its mix of businesses.
fn settings(site: &Site, seed: u64) -> SimConfig {
    let usual = SimConfig::default();
    let mut c = usual.clone();
    let e = &site.economy;
    c.world.towers = VILLAGE + AROUND;
    c.world.floors = FLOORS;
    c.world.suites_per_floor = BAYS;
    c.world.seed = seed & 0x7fff_ffff;
    c.world.initial_built_floors = [vec![0; VILLAGE], vec![FLOORS; AROUND]].concat();
    c.rent.base = e.rent;
    c.rent.scarcity = e.scarcity;
    c.lease.applicant_rate = e.viewings;
    c.elevator.initial_cars = 1;
    c.finance.maintenance_per_suite = 0.5;
    c.property.cap_rate = site.shops.cap_rate;
    // Somebody whose trade needs a certain number of people sells what those people can handle.
    let sales: Vec<f32> = (0..NS).map(|s| e.local[s] * usual.sectors.startup_headcount[s] as f32 * usual.sectors.output_per_head[s]).collect();
    let (all, usually): (f32, f32) = (sales.iter().sum(), usual.sectors.external_demand.iter().sum());
    for s in 0..NS {
        c.sectors.external_demand[s] = e.demand * usually * sales[s] / all;
    }
    crate::career::follow_rent(&mut c, &usual);
    let size = (AROUND * FLOORS * BAYS) as f64 / 168.0;
    c.finance.landlord_initial *= size;
    c.finance.vc_initial *= 2.0 * size;
    c.finance.vc_inflow *= 2.0 * size;
    c.finance.vc_cap *= 2.0 * size;
    c.workspace.freelancers *= 0.4;
    c
}
