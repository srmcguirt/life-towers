//! Forecasts of how a new business will do: one small neural network per trade.
//!
//! Given what can be known on the day a lease is signed, each network estimates the chance
//! that the business is still there after one and after three years, and what it will be
//! selling and making per day a year on if it is. They learned this from many thousands of
//! simulated businesses (`examples/train_forecast.rs`), and they inform the player and the
//! letting agent. They decide nothing in the simulation itself: the books and the daily
//! rules are ordinary arithmetic.
//!
//! The networks have two hidden layers and about six hundred weights each. Running one
//! takes a few hundred multiplications, so there is no need for a machine learning library.

use std::sync::OnceLock;

use crate::config::NS;
use crate::evolve::TRAIT_RANGE;
use crate::lease::{Applicant, Kind, Terms, YEAR};
use crate::world::{Sector, TowerWorld, Traits, credits};

pub const INPUTS: usize = 20;
pub const LAYERS: [usize; 4] = [INPUTS, 16, 12, 4];
/// Weights and biases of one network.
pub const WEIGHTS: usize = (LAYERS[0] + 1) * LAYERS[1] + (LAYERS[1] + 1) * LAYERS[2] + (LAYERS[2] + 1) * LAYERS[3];

const TRAINED: &str = include_str!("../data/forecast.txt");

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Forecast {
    /// Chance of still trading here or elsewhere in the city after one and three years.
    pub one_year: f32,
    pub three_years: f32,
    /// Per day, a year after signing, if it lasts that long.
    pub sales: f32,
    pub profit: f32,
}

/// Run one network. `hidden` receives the activations of each layer, for training.
pub fn run(weights: &[f32], input: &[f32; INPUTS], hidden: &mut [Vec<f32>; 3]) {
    let mut at = 0;
    for l in 0..3 {
        let (n_in, n_out) = (LAYERS[l], LAYERS[l + 1]);
        let (before, rest) = hidden.split_at_mut(l);
        let source: &[f32] = if l == 0 { input } else { &before[l - 1] };
        let out = &mut rest[0];
        out.clear();
        for _ in 0..n_out {
            let row = &weights[at..at + n_in + 1];
            at += n_in + 1;
            let sum: f32 = row[n_in] + row[..n_in].iter().zip(source).map(|(w, x)| w * x).sum::<f32>();
            out.push(if l < 2 { sum.tanh() } else { sum });
        }
    }
}

pub fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// Weights as text: one line per trade, numbers separated by spaces.
pub fn parse(text: &str) -> Option<Vec<Vec<f32>>> {
    let nets: Vec<Vec<f32>> =
        text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.split_whitespace().filter_map(|x| x.parse().ok()).collect()).collect();
    (nets.len() == NS && nets.iter().all(|n| n.len() == WEIGHTS)).then_some(nets)
}

fn trained() -> Option<&'static Vec<Vec<f32>>> {
    static NETS: OnceLock<Option<Vec<Vec<f32>>>> = OnceLock::new();
    NETS.get_or_init(|| parse(TRAINED)).as_ref()
}

impl TowerWorld {
    /// What is known about a business of `sector` about to sign for the office at `v`, each
    /// number scaled to be somewhere around -1 to 1. `savings_days` is how long it could pay
    /// its fixed costs, once moved in, with no sales.
    pub fn forecast_inputs(&self, v: usize, sector: Sector, terms: &Terms, savings_days: f32, traits: &Traits) -> [f32; INPUTS] {
        let s = sector.idx();
        let rent = credits(terms.rent) as f32;
        let (capacity, costs) = self.opening_plan(v, s, rent);
        let costs = costs.max(1.0);
        let j = v * NS + s;
        let mut x = [0.0; INPUTS];
        x[0] = self.entrant_load(v, s, capacity).min(3.0) - 1.0;
        x[1] = 2.0 * (self.expected_margin(v, s, rent) / costs).clamp(-1.0, 1.0);
        x[2] = 4.0 * (rent / costs) - 1.0;
        x[3] = self.bays_of(v) as f32 / 2.0 - 1.0;
        x[4] = 3.0 * (self.suitability(v, s) - 1.0);
        x[5] = 4.0 * (self.productive_share(v, s) - 0.8);
        x[6] = (savings_days / 60.0).min(4.0) - 1.0;
        x[7] = terms.free_days as f32 / 60.0;
        x[8] = terms.days as f32 / (4 * YEAR) as f32 - 1.0;
        x[9] = self.stigma[v];
        x[10] = 2.0 * (self.cycle.economy - 1.0);
        x[11] = 10.0 * self.cycle.mood;
        x[12] = 2.0 * (self.cycle.sectors[s] * self.cycle.growth[s] - 1.0);
        x[13] = (self.sector_supply[j] / (self.sector_demand[j] + self.cfg.market.epsilon_unserved)).min(3.0) - 1.0;
        for (k, (t, base)) in traits.to_array().into_iter().zip(Traits::BASELINE.to_array()).enumerate() {
            let (lo, hi) = TRAIT_RANGE[k];
            x[14 + k] = 2.0 * (t - base) / (hi - lo);
        }
        x
    }

    /// Forecast for a business about to sign. `None` if no networks have been trained.
    pub fn forecast(&self, v: usize, sector: Sector, terms: &Terms, savings_days: f32, traits: &Traits) -> Option<Forecast> {
        let net = &trained()?[sector.idx()];
        let input = self.forecast_inputs(v, sector, terms, savings_days, traits);
        let mut layers = [Vec::new(), Vec::new(), Vec::new()];
        run(net, &input, &mut layers);
        let y = &layers[2];
        let rent = credits(terms.rent) as f32;
        let (capacity, costs) = self.opening_plan(v, sector.idx(), rent);
        let one_year = sigmoid(y[0]);
        Some(Forecast { one_year, three_years: sigmoid(y[1]).min(one_year), sales: (y[2] * capacity).max(0.0), profit: y[3] * costs })
    }

    /// Forecast for somebody who has applied for one of the player's offices.
    pub fn applicant_forecast(&self, a: &Applicant) -> Option<Forecast> {
        // The networks learned from new businesses. One that is already trading has a record
        // to go by instead.
        if a.kind == Kind::Established {
            return None;
        }
        self.forecast(a.office as usize, a.sector, &a.terms, a.savings_days, &a.traits)
    }
}
