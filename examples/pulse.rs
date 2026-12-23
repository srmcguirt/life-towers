//! City vital signs, year by year, and how lettable its vacant space is.
//!
//!   cargo run --release --example pulse [years] [seed] [demand %]

use life_towers::{NUM_SECTORS, SimConfig, TowerWorld};

fn main() {
    let arg = |i: usize, default: u64| std::env::args().nth(i).and_then(|a| a.parse().ok()).unwrap_or(default);
    let mut cfg = SimConfig::default();
    cfg.world.seed = arg(2, 20261220);
    // Try out a stronger or weaker market, in percent of normal.
    for d in &mut cfg.sectors.external_demand {
        *d *= arg(3, 100) as f32 / 100.0;
    }
    let mut w = TowerWorld::settled(cfg, 900);
    println!("year  let%  firms staff births deaths moves renewed  rent/bay  viable vacancies (of all vacant)");
    for _ in 0..arg(1, 15) {
        let (mut b, mut d, mut m, mut r) = (0, 0, 0, 0);
        for _ in 0..365 {
            w.step();
            b += w.stats.births.iter().sum::<u32>();
            d += w.stats.deaths.iter().sum::<u32>();
            m += w.stats.relocations;
            r += w.stats.renewed;
        }
        let vacant: Vec<usize> = (0..w.total_suites()).filter(|&v| w.lettable(v)).collect();
        let viable = vacant.iter().filter(|&&v| (0..NUM_SECTORS).any(|s| w.in_demand(v, s) && w.expected_margin(v, s, w.office_rent(v)) > w.cfg.birth.min_margin)).count();
        println!(
            "{}  {:4.0}  {:5} {:5} {b:6} {d:6} {m:5} {r:7}  {:8.1}  {viable} of {}",
            w.date().year, 100.0 * w.stats.occupancy(), w.stats.total_firms(), w.stats.total_heads(), w.stats.mean_rent, vacant.len()
        );
    }
    for t in 0..w.num_towers {
        let floors: Vec<String> = (0..w.floors).filter(|f| w.floor_built[t * w.floors + f] > 0).map(|f| format!("{}/{}", w.floor_occupied[t * w.floors + f], w.floor_built[t * w.floors + f])).collect();
        println!("tower {t}: let bays by floor {}, elevator load {:.2}, wait {:.1} min", floors.join(" "), w.elevators[t].load, w.elevators[t].wait);
    }
}
