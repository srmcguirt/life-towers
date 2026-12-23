//! Does evolution do anything? The same cities with nobody changing, with inheritance
//! only, and with learning from neighbours as well.
//!
//!   cargo run --release --example evolution [years]

use life_towers::evolve::{TRAIT_NAMES, describe};
use life_towers::{SimConfig, TowerWorld, Traits};
use rayon::prelude::*;
use std::collections::BTreeMap;

fn main() {
    let years: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(40);
    let runs = 12;
    for (name, mutation, learning) in [("frozen", 0.0, 0.0), ("inheritance", 0.05, 0.0), ("and learning", 0.05, 0.6)] {
        let (mut deaths, mut staff, mut firms, mut lessons) = (0u64, 0.0, 0.0, 0u64);
        let (mut start, mut end) = ([0.0f32; 6], [0.0f32; 6]);
        let mut kinds: BTreeMap<String, u32> = BTreeMap::new();
        for seed in 0..runs {
            let mut cfg = SimConfig::default();
            cfg.world.seed = 7000 + seed;
            cfg.birth.mutation = mutation;
            cfg.evolution.learning = learning;
            let from_env = |k: &str, x: &mut f32| *x = std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(*x);
            from_env("SAVINGS", &mut cfg.evolution.respect_for_savings);
            from_env("CURIOUS", &mut cfg.evolution.curiosity);
            let mut w = TowerWorld::settled(cfg, 900);
            for (a, b) in start.iter_mut().zip(w.mean_traits()) {
                *a += b / runs as f32;
            }
            for _ in 0..years * 365 {
                w.step();
                deaths += w.stats.deaths.iter().sum::<u32>() as u64;
                lessons += (w.stats.copied + w.stats.experiments) as u64;
                let days = (years * 365 * runs) as f64;
                staff += w.stats.total_heads() as f64 / days;
                firms += w.stats.total_firms() as f64 / days;
            }
            for (a, b) in end.iter_mut().zip(w.mean_traits()) {
                *a += b / runs as f32;
            }
            for i in 0..w.pop.len() {
                let mut d = describe(&w.pop.traits(i));
                d.truncate(2);
                *kinds.entry(if d.is_empty() { "ordinary".into() } else { d.join(" + ") }).or_default() += 1;
            }
        }
        println!("{name}: {firms:.0} firms, {staff:.0} staff, {:.1} failures per 100 firms a year, {:.1} changes per firm per 10 years", 100.0 * deaths as f64 / (firms * (years * runs) as f64), 10.0 * lessons as f64 / (firms * (years * runs) as f64));
        let drift: Vec<String> = (0..6).map(|k| format!("{} {:.2}->{:.2}", TRAIT_NAMES[k].0, start[k], end[k])).collect();
        println!("   {}", drift.join(", "));
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_by_key(|k| std::cmp::Reverse(k.1));
        println!("   commonest at the end: {}", kinds.iter().take(6).map(|(k, n)| format!("{k} ({n})")).collect::<Vec<_>>().join("; "));
    }
    fitness();
}

/// Are evolved traits really better? Let cities evolve for forty years, then give every other
/// business ordinary traits again and see which half is still there five years later.
fn fitness() {
    let results: Vec<[u32; 4]> = (0..24u64)
        .into_par_iter()
        .map(|seed| {
            let mut cfg = SimConfig::default();
            cfg.world.seed = 9_000 + seed;
            let mut w = TowerWorld::settled(cfg, 900);
            w.run(40 * 365);
            // Nobody learns from here on, or the reset half would copy the other.
            w.cfg.evolution.learning = 0.0;
            let mut n = [0u32; 4];
            let mut group = Vec::new();
            for i in 0..w.pop.len() {
                let reset = (w.pop.uid[i] % 2) as usize;
                if reset == 1 {
                    w.pop.set_traits(i, Traits::BASELINE);
                }
                n[reset] += 1;
                group.push((w.pop.uid[i], reset));
            }
            w.run(5 * 365);
            for (uid, reset) in group {
                n[2 + reset] += w.firm_by_uid(uid).is_some() as u32;
            }
            n
        })
        .collect();
    let n = results.iter().fold([0u32; 4], |a, b| std::array::from_fn(|k| a[k] + b[k]));
    let pc = |a: u32, b: u32| 100.0 * a as f64 / b as f64;
    println!("fitness test: five years on, {:.0}% of {} evolved businesses are still there and {:.0}% of {} reset to ordinary traits", pc(n[2], n[0]), n[0], pc(n[3], n[1]), n[1]);
}
