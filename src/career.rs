//! The career: start with one building in a small town, and open in bigger places.
//!
//! Each kind of place is a few settings laid over the calibrated city
//! (`config/cities.toml`): how many buildings, how high they may go, what rents, floors and
//! building work cost, and how much custom there is. Within a kind, every place has its own
//! name, its own layout and two trades it is strong in.
//!
//! Bigger places open up as the player's fortune grows. Nothing has to be given up for them:
//! every city the player has opened in runs on, under a letting agent, and they can switch
//! between them. There is one bank account, one calendar and one national economy, so a
//! recession at home is a recession everywhere. Loans stay with the floors they were raised on.

use std::sync::OnceLock;

use serde::Deserialize;

use crate::config::{NS, SimConfig};
use crate::rng::philox2;
use crate::world::{Money, Sector, TowerWorld, cents};

/// Days a place has been going when the player arrives.
pub const SETTLE: u64 = 900;
/// How much more custom a place's strong trades get than they would elsewhere.
const STRENGTH: f32 = 1.35;
/// Rent as a share of sales in the calibrated city (`examples/trades.rs`). Businesses pass a
/// dearer or cheaper location on in their prices, or cafes could not exist in a big city.
const RENT_SHARE: [f32; NS] = [0.051, 0.036, 0.033, 0.067, 0.039, 0.054, 0.048, 0.042];

/// Set prices to suit the rents of a place.
pub(crate) fn follow_rent(c: &mut SimConfig, usual: &SimConfig) {
    for s in 0..NS {
        c.sectors.output_per_head[s] = usual.sectors.output_per_head[s] * (1.0 + RENT_SHARE[s] * (c.rent.base / usual.rent.base - 1.0));
    }
}

/// One rung of the ladder.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kind {
    #[serde(rename = "kind")]
    pub name: String,
    /// Several of them, for the middle of a sentence.
    pub many: String,
    pub about: String,
    pub towers: usize,
    pub bays: usize,
    pub floors: usize,
    pub built: Vec<usize>,
    pub cars: u32,
    pub floors_per_car: u32,
    pub rent: f32,
    pub demand: f32,
    #[serde(rename = "yield")]
    pub cap_rate: f64,
    pub build_cost: f64,
    pub upkeep: f64,
    pub car_cost: f32,
    pub stake: f64,
    pub goal: f64,
}

/// Every kind of place, smallest first.
pub fn kinds() -> &'static [Kind] {
    #[derive(Deserialize)]
    struct File {
        city: Vec<Kind>,
    }
    static KINDS: OnceLock<Vec<Kind>> = OnceLock::new();
    KINDS.get_or_init(|| {
        let file: File = toml::from_str(include_str!("../config/cities.toml")).expect("config/cities.toml is valid");
        assert!(!file.city.is_empty(), "a career needs somewhere to start");
        file.city
    })
}

impl Kind {
    /// Bays standing when the player arrives.
    pub fn standing(&self) -> usize {
        (0..self.towers).map(|t| self.built[t % self.built.len()] * self.bays).sum()
    }
}

/// One particular town or city.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Index into [`kinds`].
    pub rung: usize,
    pub name: String,
    pub seed: u64,
    /// The trades with more custom than usual here.
    pub strong: [Sector; 2],
}

impl Place {
    fn new(rung: usize, seed: u64) -> Self {
        let (a, b) = philox2(seed, 0, 0, 0x7031);
        let first = (a % NS as u64) as usize;
        let second = (first + 1 + (b % (NS as u64 - 1)) as usize) % NS;
        Place { rung, name: place_name(rung, seed), seed, strong: [Sector::from_idx(first), Sector::from_idx(second)] }
    }

    pub fn kind(&self) -> &'static Kind {
        &kinds()[self.rung]
    }

    /// `base` with everything that makes this place what it is laid over it. `economy` is the
    /// seed of the national economy, which every place shares.
    pub fn settings(&self, base: &SimConfig, economy: u64) -> SimConfig {
        let (k, usual) = (self.kind(), SimConfig::default());
        let mut c = base.clone();
        c.world.towers = k.towers;
        c.world.floors = k.floors;
        c.world.suites_per_floor = k.bays;
        c.world.seed = self.seed;
        c.world.initial_built_floors = k.built.clone();
        c.world.elevator_column = None;
        c.macro_cycle.seed = Some(economy);
        c.rent.base = k.rent;
        c.elevator.initial_cars = k.cars;
        c.elevator.floors_per_car = k.floors_per_car;
        c.elevator.car_cost = k.car_cost;
        c.property.cap_rate = k.cap_rate;
        c.property.player_initial = k.stake;
        c.finance.build_cost_per_suite = k.build_cost;
        c.finance.maintenance_per_suite = k.upkeep;
        // Landlords and investors in proportion to the space there is.
        let standard = usual.world.suites_per_floor * (0..usual.world.towers).map(|t| usual.world.initial_built_floors[t % usual.world.initial_built_floors.len()]).sum::<usize>();
        let size = k.standing() as f64 / standard as f64;
        c.finance.landlord_initial = usual.finance.landlord_initial * size;
        c.finance.vc_initial = usual.finance.vc_initial * size;
        c.finance.vc_inflow = usual.finance.vc_inflow * size;
        c.finance.vc_cap = usual.finance.vc_cap * size;
        c.workspace.freelancers = usual.workspace.freelancers * k.demand;
        // The same custom in all, with more of it in the strong trades.
        let strong = |s: usize| self.strong.iter().any(|x| x.idx() == s);
        let all: f32 = usual.sectors.external_demand.iter().sum();
        let special: f32 = (0..NS).filter(|&s| strong(s)).map(|s| usual.sectors.external_demand[s]).sum();
        let rest = (all - STRENGTH * special) / (all - special);
        for s in 0..NS {
            c.sectors.external_demand[s] = usual.sectors.external_demand[s] * k.demand * if strong(s) { STRENGTH } else { rest };
        }
        follow_rent(&mut c, &usual);
        c
    }

    /// The place as it stands on a day of the career, with `cash` in the player's account.
    pub fn arrive(&self, base: &SimConfig, economy: u64, day: u64, cash: Money) -> TowerWorld {
        let mut world = TowerWorld::settled_by(self.settings(base, economy), SETTLE, day);
        world.set_player_cash(cash);
        world
    }
}

/// Settings of some place of a kind, for tests and training.
pub fn typical(rung: usize, seed: u64) -> SimConfig {
    Place::new(rung.min(kinds().len() - 1), seed).settings(&SimConfig::default(), seed)
}

/// A city the player has opened in but is not looking at. It runs on, day by day, with a
/// letting agent in charge. Its `player` account is empty: the money is where the player is.
pub struct City {
    pub place: Place,
    pub world: TowerWorld,
    /// Days since the career began.
    pub since: u64,
}

pub struct Career {
    /// Decides the economy, and which places there are.
    pub seed: u64,
    pub here: Place,
    pub since: u64,
    pub away: Vec<City>,
    /// The highest kind of place that has opened up so far.
    pub reached: usize,
}

impl Career {
    /// Begin at a rung, with that rung's stake.
    pub fn begin(base: &SimConfig, seed: u64, rung: usize) -> (Career, TowerWorld) {
        // Seeds are written to settings files, which hold signed numbers.
        let seed = seed & 0x7fff_ffff;
        let here = place(seed, rung.min(kinds().len() - 1), 0);
        let world = here.arrive(base, seed, 0, cents(here.kind().stake));
        (Career { seed, reached: here.rung, here, since: 0, away: Vec::new() }, world)
    }

    /// Net worth, all cities together, at which the next kind of place opens up. For the last
    /// kind it is the goal of the game.
    pub fn goal(&self) -> Money {
        cents(kinds()[self.reached].goal)
    }

    /// Has the player made it to the end of the ladder?
    pub fn finished(&self, world: &TowerWorld) -> bool {
        self.reached + 1 == kinds().len() && self.worth(world) >= self.goal()
    }

    /// Cash and property less loans, in every city. `world` is the one the player is in.
    pub fn worth(&self, world: &TowerWorld) -> Money {
        world.net_worth() + self.away.iter().map(|c| c.world.net_worth()).sum::<Money>()
    }

    /// Open up the next kind of place if the player is now worth enough. True on the day.
    pub fn climb(&mut self, world: &TowerWorld) -> bool {
        let next = self.reached + 1 < kinds().len() && self.worth(world) >= self.goal();
        self.reached += next as usize;
        next
    }

    /// Places the player could open in and has not: two of every kind reached so far, the
    /// biggest first.
    pub fn openings(&self) -> Vec<Place> {
        let known = |p: &Place| *p == self.here || self.away.iter().any(|c| c.place == *p);
        (0..=self.reached).rev().flat_map(|rung| (0..2).map(move |k| (rung, k))).map(|(rung, k)| place(self.seed, rung, k)).filter(|p| !known(p)).collect()
    }

    /// Run the other cities for a day. There is one bank account, so each of them finds the
    /// whole of it there when its bills fall due. Returns the names of places where the bank
    /// took floors.
    pub fn step_away(&mut self, world: &mut TowerWorld) -> Vec<String> {
        let mut lost = Vec::new();
        for c in &mut self.away {
            c.world.wire(world.ledger.player);
            world.wire(-world.ledger.player);
            c.world.step();
            world.wire(c.world.ledger.player);
            c.world.wire(-c.world.ledger.player);
            if c.world.stats.floors_foreclosed > 0 {
                lost.push(c.place.name.clone());
            }
        }
        lost
    }

    /// Go to a city the player already knows, taking the bank account along.
    pub fn travel(&mut self, world: &mut TowerWorld, to: usize) {
        let City { place, world: next, since } = self.away.remove(to);
        self.leave(world, place, next, since);
    }

    /// Open in a new place, as [`Place::arrive`] found it today.
    pub fn open(&mut self, world: &mut TowerWorld, place: Place, new: TowerWorld) {
        debug_assert_eq!(world.tick, new.tick);
        let today = world.tick;
        self.leave(world, place, new, today);
    }

    fn leave(&mut self, world: &mut TowerWorld, place: Place, mut next: TowerWorld, since: u64) {
        next.wire(world.ledger.player - next.ledger.player);
        world.wire(-world.ledger.player);
        next.letting_agent = std::mem::replace(&mut world.letting_agent, true);
        next.sandbox = world.sandbox;
        world.sandbox = false;
        self.away.push(City { place: std::mem::replace(&mut self.here, place), world: std::mem::replace(world, next), since: std::mem::replace(&mut self.since, since) });
    }
}

/// The `k`th place of a kind that a career comes across.
fn place(seed: u64, rung: usize, k: u64) -> Place {
    let at = |try_: u64| Place::new(rung, philox2(seed, rung as u64, k + 2 * try_, 0x7030).0 & 0x7fff_ffff);
    let mut out = at(0);
    // Two offers should be a real choice: different names, not the same strong trades.
    if k > 0 {
        let other = place(seed, rung, 0);
        let mut try_ = 0;
        while (out.name == other.name || out.strong.iter().all(|s| other.strong.contains(s))) && try_ < 20 {
            try_ += 1;
            out = at(try_);
        }
    }
    out
}

fn place_name(rung: usize, seed: u64) -> String {
    const START: [&str; 20] = [
        "Mill", "Ash", "Fern", "Oak", "Clear", "Red", "Stone", "Elm", "Wren", "Fox", "Birch", "Cold", "Amber", "Hazel", "Lark", "Otter", "Rock", "Silver", "Plum", "Black",
    ];
    const TOWN: [&str; 10] = ["brook", "field", "ton", "dale", "wood", "ford", "burg", "ridge", "creek", "ville"];
    const CITY: [&str; 6] = ["port", "haven", "mouth", "bridge", "gate", "minster"];
    let (a, b) = philox2(seed, 0, 1, 0x7032);
    let start = START[(a % START.len() as u64) as usize];
    let pick = |ends: &[&str]| format!("{start}{}", ends[(b % ends.len() as u64) as usize]);
    match rung {
        0 | 1 => pick(&TOWN),
        2 => pick(&CITY),
        _ => format!("{} City", pick(&CITY)),
    }
}
