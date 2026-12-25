//! Travel time and the demand / supply fields it shapes.
//!
//! A person at suite `u` is willing to make the trip to suite `v` with weight
//!
//! ```text
//! W(u, v) = exp(-minutes(u, v) / patience_s)
//! ```
//!
//! where `patience_s` is how long a customer of sector `s` will travel. This is the
//! steady state of the handover spec's diffusion-with-decay equation (in one dimension
//! its Green's function is exactly an exponential). People cross a building in minutes
//! and a tick is a day, so the field has always settled by the time anyone trades:
//! there is nothing to time-step and no CFL limit.
//!
//! Minutes come from real geometry: walking along the hallway, and between floors the
//! quicker of the stairs or the elevator (wait + doors + ride). Both live at the core
//! column, so a trip to another floor is walk-to-core, vertical trip, walk-from-core.
//! That makes `W` separable, and one field costs `O(suites + floors^2)` to apply.
//!
//! `W` is symmetric, which the market clearing in [`crate::tick`] relies on.

use serde::{Deserialize, Serialize};

use crate::config::{ElevatorCfg, NS, SimConfig, TravelCfg};

/// Weights below this are treated as "nobody makes that trip".
const NEGLIGIBLE: f32 = 1e-4;

/// How one tower's elevators are coping today.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ElevatorState {
    /// Minutes for one car to run to the top and back, stopping on the way.
    pub round_trip: f32,
    /// People the bank can lift in the morning rush.
    pub rush_capacity: f32,
    /// Rush-hour riders divided by that capacity.
    pub load: f32,
    /// Average wait for a car, in minutes.
    pub wait: f32,
}

impl ElevatorState {
    /// `top` is the highest built floor. More cars shorten the gap between arrivals;
    /// taller towers lengthen the round trip; a crowded bank makes people miss cars.
    pub fn compute(travel: &TravelCfg, cfg: &ElevatorCfg, top: usize, cars: u32, riders: f32) -> Self {
        let cars = cars.max(1) as f32;
        let round_trip = 2.0 * top as f32 * travel.ride_minutes_per_floor + cfg.stops_per_trip * travel.stop_minutes;
        let rush_capacity = cars * cfg.persons_per_car * cfg.rush_minutes / round_trip.max(0.1);
        let load = riders / rush_capacity;
        let wait = 0.5 * round_trip / cars * (1.0 + cfg.crowding * load * load);
        ElevatorState { round_trip, rush_capacity, load, wait }
    }
}

/// Travel times and willingness-to-travel weights for one tower on one day.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TravelKernel {
    pub core: usize,
    pub walk: f32,
    /// Minutes between two floors `d` apart, by the quicker of stairs and elevator.
    pub vertical: Vec<f32>,
    /// `exp(-walk * d / patience)` for a hallway distance of `d` suites.
    pub hop: Vec<[f32; NS]>,
    /// `exp(-vertical[d] / patience)`.
    pub climb: Vec<[f32; NS]>,
    /// Floors at or above this are unbuilt.
    pub floors: usize,
}

impl TravelKernel {
    pub fn rebuild(&mut self, cfg: &SimConfig, elevator: &ElevatorState, built_floors: usize, suites: usize) {
        let t = &cfg.travel;
        self.core = cfg.elevator_column();
        self.walk = t.walk_minutes_per_suite;
        self.floors = built_floors;
        self.vertical.clear();
        self.vertical.extend((0..built_floors.max(1)).map(|d| {
            if d == 0 {
                0.0
            } else {
                let d = d as f32;
                (t.stairs_minutes_per_floor * d).min(elevator.wait + t.stop_minutes + t.ride_minutes_per_floor * d)
            }
        }));
        let weights = |minutes: f32| -> [f32; NS] { std::array::from_fn(|s| (-minutes / cfg.sectors.patience_minutes[s]).exp()) };
        self.hop.clear();
        self.hop.extend((0..suites.max(1)).map(|d| weights(self.walk * d as f32)));
        self.climb.clear();
        self.climb.extend(self.vertical.iter().map(|&m| weights(m)));
    }

    /// Minutes from the street door (at the core of floor 0) to a suite.
    #[inline]
    pub fn from_street(&self, floor: usize, suite: usize) -> f32 {
        self.vertical.get(floor).copied().unwrap_or(0.0) + self.walk * suite.abs_diff(self.core) as f32
    }

    /// Minutes between two suites of the tower.
    pub fn minutes(&self, a: (usize, usize), b: (usize, usize)) -> f32 {
        if a.0 == b.0 {
            self.walk * a.1.abs_diff(b.1) as f32
        } else {
            let climb = self.vertical.get(a.0.abs_diff(b.0)).copied().unwrap_or(f32::INFINITY);
            climb + self.walk * (a.1.abs_diff(self.core) + b.1.abs_diff(self.core)) as f32
        }
    }

    /// `W(a, b)` for one sector; `a` and `b` are `(floor, suite)`.
    #[inline]
    pub fn weight(&self, sector: usize, a: (usize, usize), b: (usize, usize)) -> f32 {
        if a.0 == b.0 {
            self.hop[a.1.abs_diff(b.1)][sector]
        } else {
            match self.climb.get(a.0.abs_diff(b.0)) {
                Some(c) => c[sector] * (self.hop[a.1.abs_diff(self.core)][sector] * self.hop[b.1.abs_diff(self.core)][sector]),
                None => 0.0,
            }
        }
    }

    /// `field <- W field`, in place. Layout is `[floor][suite][sector]`.
    ///
    /// Left and right contributions are always paired before they join the total, so a
    /// tower and its mirror image give bit-identical results.
    pub fn apply(&self, field: &mut [f32], scratch: &mut [f32], built: &[f32], suites: usize) {
        #[inline(always)]
        fn cell(buf: &[f32], i: usize) -> &[f32; NS] {
            buf[i * NS..i * NS + NS].try_into().unwrap()
        }
        let hop1 = self.hop[1.min(self.hop.len() - 1)];

        // What each floor sends to its core.
        let mut at_core = vec![[0.0f32; NS]; self.floors];
        let mut busy = vec![false; self.floors];
        for f in 0..self.floors {
            let base = f * suites;
            let mut sum = *cell(field, base + self.core);
            for d in 1..suites {
                let left = if d <= self.core { *cell(field, base + self.core - d) } else { [0.0; NS] };
                let right = if self.core + d < suites { *cell(field, base + self.core + d) } else { [0.0; NS] };
                for s in 0..NS {
                    sum[s] += self.hop[d][s] * (left[s] + right[s]);
                }
            }
            busy[f] = sum.iter().any(|&v| v > 0.0);
            at_core[f] = sum;
        }

        for g in 0..self.floors {
            let base = g * suites;
            // Same floor: two one-sided exponential sweeps.
            let mut acc = [0.0f32; NS];
            for x in 0..suites {
                let out: &mut [f32; NS] = (&mut scratch[(base + x) * NS..(base + x) * NS + NS]).try_into().unwrap();
                *out = acc;
                let q = cell(field, base + x);
                for s in 0..NS {
                    acc[s] = (acc[s] + q[s]) * hop1[s];
                }
            }
            // Everything arriving from other floors.
            let mut arrive = [0.0f32; NS];
            for f in 0..self.floors {
                if f != g && busy[f] {
                    let c = &self.climb[f.abs_diff(g)];
                    for s in 0..NS {
                        arrive[s] += c[s] * at_core[f][s];
                    }
                }
            }
            let mut acc = [0.0f32; NS];
            for x in (0..suites).rev() {
                let i = base + x;
                let q = *cell(field, i);
                let spread = &self.hop[x.abs_diff(self.core)];
                let open = built[i];
                let left = *cell(scratch, i);
                let out: &mut [f32; NS] = (&mut field[i * NS..i * NS + NS]).try_into().unwrap();
                for s in 0..NS {
                    out[s] = open * (q[s] + (left[s] + acc[s]) + spread[s] * arrive[s]);
                    acc[s] = (acc[s] + q[s]) * hop1[s];
                }
            }
        }
        // Nothing is built up here, so nothing can be here.
        field[self.floors * suites * NS..].fill(0.0);
    }

    /// Can a customer of `sector` plausibly get from floor `a` to floor `b`?
    #[inline]
    pub fn floor_in_reach(&self, sector: usize, a: usize, b: usize) -> bool {
        self.climb.get(a.abs_diff(b)).is_some_and(|c| c[sector] > NEGLIGIBLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: usize = 7;
    const S: usize = 9;

    fn kernel(riders: f32) -> TravelKernel {
        let cfg = SimConfig::default();
        let elevator = ElevatorState::compute(&cfg.travel, &cfg.elevator, F - 1, 1, riders);
        let mut k = TravelKernel::default();
        let mut cfg = cfg;
        cfg.world.suites_per_floor = S;
        k.rebuild(&cfg, &elevator, F, S);
        k
    }

    #[test]
    fn fast_sweeps_match_the_pairwise_definition() {
        let k = kernel(50.0);
        let mut built = vec![1.0f32; F * S];
        built[2 * S + 1] = 0.0;
        let mut field: Vec<f32> = (0..F * S * NS).map(|i| if built[i / NS] > 0.0 { ((i * 37) % 11) as f32 } else { 0.0 }).collect();
        let before = field.clone();
        k.apply(&mut field, &mut vec![0.0; F * S * NS], &built, S);
        for v in 0..F * S {
            for s in 0..NS {
                let direct: f64 = (0..F * S)
                    .map(|u| (k.weight(s, (v / S, v % S), (u / S, u % S)) * before[u * NS + s]) as f64)
                    .sum::<f64>()
                    * built[v] as f64;
                let got = field[v * NS + s] as f64;
                assert!((direct - got).abs() <= 1e-4 * direct.max(1.0), "suite {v} sector {s}: {got} vs {direct}");
            }
        }
    }

    #[test]
    fn weights_are_symmetric_and_agree_with_travel_minutes() {
        let k = kernel(50.0);
        let cfg = SimConfig::default();
        for (a, b) in [((0, 0), (4, 8)), ((3, 2), (3, 7)), ((6, 4), (0, 4)), ((5, 1), (5, 1))] {
            for s in 0..NS {
                assert_eq!(k.weight(s, a, b), k.weight(s, b, a));
                let expected = (-k.minutes(a, b) / cfg.sectors.patience_minutes[s]).exp();
                assert!((k.weight(s, a, b) - expected).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn crowding_and_height_slow_the_elevator_and_cars_speed_it_up() {
        let cfg = SimConfig::default();
        let wait = |top, cars, riders| ElevatorState::compute(&cfg.travel, &cfg.elevator, top, cars, riders).wait;
        assert!(wait(10, 2, 400.0) > wait(10, 2, 50.0));
        assert!(wait(40, 2, 50.0) > wait(10, 2, 50.0));
        assert!(wait(10, 4, 400.0) < wait(10, 2, 400.0));
        // However bad the queue, nobody waits longer than the stairs would take.
        let jammed = kernel(1.0e6);
        for d in 1..F {
            assert!((jammed.vertical[d] - cfg.travel.stairs_minutes_per_floor * d as f32).abs() < 1e-5);
        }
    }
}
