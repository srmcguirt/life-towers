//! How long new businesses last, next to the US figures.
//!
//!   cargo run --release --example survival
//!
//! US private-sector establishments (BLS Business Employment Dynamics, table 7, cohorts of
//! 1994 to 2018): about 79% last one year, 50% five years and 33 to 35% ten years.

use life_towers::{SimConfig, TowerWorld};
use std::collections::HashMap;

fn main() {
    let ages = [1u64, 3, 5, 10];
    let (mut born, mut alive, mut let_share, mut by_sector) = (0u32, [0u32; 4], 0.0, [[0u32; 3]; 5]);
    let (runs, years) = (16u64, 34u64);
    for seed in 0..runs {
        let mut cfg = SimConfig::default();
        cfg.world.seed = 4000 + seed;
        for pair in std::env::args().skip(1) {
            let (k, v) = pair.split_once('=').expect("key=value");
            let v: f32 = v.parse().unwrap();
            match k {
                "shock_days" => cfg.firm.shock_days = v,
                "shock_chance" => cfg.firm.shock_chance = v,
                "cushion" => cfg.birth.first_year_cushion = v,
                "prudence" => cfg.birth.least_prudence = v,
                "stress" => cfg.birth.stress = v,
                "reserve" => cfg.firm.reserve_days = v,
                _ => panic!("unknown setting {k}"),
            }
        }
        let mut w = TowerWorld::settled(cfg, 900);
        let mut since: HashMap<u64, (u64, usize)> = HashMap::new();
        let mut next = w.next_uid;
        for day in 0..years * 365 {
            w.step();
            let_share += w.stats.occupancy() as f64 / (years * 365 * runs) as f64;
            if day < (years - 11) * 365 {
                for u in next..w.next_uid {
                    let a = w.pop.sector[w.firm_by_uid(u).unwrap()].idx();
                    since.insert(u, (day, a));
                    by_sector[a][0] += 1;
                }
                next = w.next_uid;
            }
            for (&u, &(d, a)) in &since {
                if let Some(k) = ages.iter().position(|&y| day - d == y * 365) && w.firm_by_uid(u).is_some() {
                    alive[k] += 1;
                    by_sector[a][1] += (k == 0) as u32;
                    by_sector[a][2] += (k == 2) as u32;
                }
            }
        }
        born += since.len() as u32;
    }
    let pc = |n: u32, of: u32| 100.0 * n as f64 / of.max(1) as f64;
    println!("{born} founded; still here after 1, 3, 5, 10 years: {}; city {:.0}% let", alive.map(|n| format!("{:.0}%", pc(n, born))).join(" "), 100.0 * let_share);
    let sectors: Vec<String> = by_sector.iter().zip(life_towers::Sector::ALL).map(|(b, s)| format!("{} {}: {:.0}% {:.0}%", s.name(), b[0], pc(b[1], b[0]), pc(b[2], b[0]))).collect();
    println!("   founded, 1 and 5 years by trade: {}", sectors.join("; "));
}
