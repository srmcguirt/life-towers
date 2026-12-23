//! How the kinds of applicant turn out: who applies, what they offer, who is still there.
//!
//!   cargo run --release --example lettings [improved]

use life_towers::{Fit, Kind, Sector, SimConfig, TowerWorld, credits};
use std::collections::BTreeMap;

fn main() {
    // (offices taken, still trading a year on, still trading three years on, rent offered, estimate)
    let mut tally: BTreeMap<&str, (u32, u32, u32, f64, f64)> = BTreeMap::new();
    let mut applied: BTreeMap<&str, u32> = BTreeMap::new();
    let (mut let_share, mut deaths, mut rent) = (0.0f64, 0u32, 0.0f64);
    let (mut vacant_days, mut waiting, mut choice) = (0u64, 0u64, 0u64);
    for seed in 0..12 {
        let mut cfg = SimConfig::default();
        cfg.world.seed = 500 + seed;
        cfg.property.player_initial = 9.0e6;
        if let Some(d) = std::env::var("DEMAND").ok().and_then(|d| d.parse::<f32>().ok()) {
            cfg.sectors.external_demand.iter_mut().for_each(|x| *x *= d);
        }
        if let Ok(f) = std::env::var("FLOORS") {
            cfg.world.initial_built_floors = f.split(',').map(|x| x.parse().unwrap()).collect();
        }
        let mut w = TowerWorld::settled(cfg, 900);
        for slot in [2, 4, 5, w.floors + 1, w.floors + 3] {
            w.buy_floor(slot).unwrap();
        }
        if std::env::args().nth(1).is_some_and(|a| a == "improved") {
            for v in 0..w.total_suites() {
                let trade = [Sector::TechStartup, Sector::FinanceLaw, Sector::Logistics][v / 2 % 3];
                if w.controls(v) && w.lettable(v) {
                    let _ = w.fit_out(v, Fit::For(trade));
                }
            }
        }
        let mut taken: Vec<(u64, u64, Kind, f64, f64)> = Vec::new();
        let mut newest = w.next_uid;
        for day in 0..15 * 365u64 {
            w.step();
            let_share += w.stats.occupancy() as f64 / (12.0 * 15.0 * 365.0);
            rent += w.stats.mean_rent as f64 / (12.0 * 15.0 * 365.0);
            deaths += w.stats.deaths.iter().sum::<u32>();
            for a in w.applicants.iter().filter(|a| a.uid >= newest) {
                *applied.entry(a.kind.name()).or_default() += 1;
            }
            newest = w.next_uid;
            for v in (0..w.total_suites()).filter(|&v| w.controls(v) && w.lettable(v)) {
                let n = w.applicants.iter().filter(|a| a.office as usize == v).count();
                vacant_days += 1;
                waiting += (n > 0) as u64;
                choice += (n > 1) as u64;
            }
            if day % 20 == 0 && day < 12 * 365 {
                // Take whoever, as long as it is a different kind from last time.
                let last = taken.last().map(|t| t.2);
                if let Some(a) = w.applicants.iter().find(|a| Some(a.kind) != last).cloned() {
                    let offer = credits(a.terms.rent) / credits(w.going_rent(a.office as usize));
                    let odds = w.prospects(&a);
                    if w.accept(a.uid).is_ok() {
                        taken.push((a.uid, day, a.kind, offer, odds));
                    }
                }
            }
            for &(uid, from, kind, ..) in &taken {
                let e = tally.entry(kind.name()).or_default();
                if w.firm_by_uid(uid).is_some() {
                    e.1 += (day == from + 365) as u32;
                    e.2 += (day == from + 3 * 365) as u32;
                }
            }
        }
        for (_, _, kind, offer, odds) in taken {
            let e = tally.entry(kind.name()).or_default();
            e.0 += 1;
            e.3 += offer;
            e.4 += odds;
        }
    }
    println!("city {:.0}% let, rent {rent:.1} a bay, {:.1} failures a year", 100.0 * let_share, deaths as f64 / 180.0);
    println!("{:.1} applicants a year on 60 bays of the player's", applied.values().sum::<u32>() as f64 / 180.0);
    println!("vacant offices: somebody interested {:.0}% of the time, a choice {:.0}%", 100.0 * waiting as f64 / vacant_days as f64, 100.0 * choice as f64 / vacant_days as f64);
    for (kind, (n, one, three, offer, odds)) in tally {
        let f = n.max(1) as f64;
        println!(
            "{kind:28} applied {:4}, let to {n:4}: offered {:3.0}% of the going rent, estimate {:.2}; there after 1 year {:3.0}%, 3 years {:3.0}%",
            applied.get(kind).unwrap_or(&0), 100.0 * offer / f, odds / f, 100.0 * one as f64 / f, 100.0 * three as f64 / f
        );
    }
}
