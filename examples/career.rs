//! Play whole careers with the simple strategies: how long does each place take?
//!
//!   cargo run --release --example career [careers] [years]

mod bots;

use bots::{Record, Style, turn};
use life_towers::career::{Career, kinds};
use life_towers::{SimConfig, credits};
use rayon::prelude::*;

fn main() {
    let arg = |i: usize, default: u64| std::env::args().nth(i).and_then(|a| a.parse().ok()).unwrap_or(default);
    let (careers, years) = (arg(1, 16), arg(2, 60));
    let rungs = kinds().len();
    // The last player keeps what they own when they open somewhere new; the others sell up.
    for (style, keeps) in [(Style::Buyer, false), (Style::Developer, false), (Style::Careful, false), (Style::Careful, true)] {
        // Per career: years spent in each place that was finished, and how it ended.
        let runs: Vec<(Vec<f64>, usize, f64, u32, f64)> = (0..careers)
            .into_par_iter()
            .map(|seed| {
                let (mut career, mut world) = Career::begin(&SimConfig::default(), 300 + seed, 0);
                let (mut took, mut lost, mut slowest) = (Vec::new(), 0, 0.0f64);
                let mut r = Record::default();
                let mut since = 0;
                for day in 0..years * 365 {
                    turn(&mut world, style, day, &mut r);
                    lost += career.step_away(&mut world).len() as u32;
                    if day % 30 != 0 {
                        continue;
                    }
                    if career.finished(&world) {
                        took.push((day - since) as f64 / 365.0);
                        break;
                    }
                    if career.climb(&world) {
                        took.push((day - since) as f64 / 365.0);
                        since = day;
                        if !keeps {
                            world.sell_up();
                        }
                        let started = std::time::Instant::now();
                        let place = career.openings().swap_remove((seed % 2) as usize);
                        let new = place.arrive(&world.cfg, career.seed, world.tick, 0);
                        slowest = slowest.max(started.elapsed().as_secs_f64());
                        career.open(&mut world, place, new);
                        world.check_invariants().unwrap();
                        for c in &career.away {
                            c.world.check_invariants().unwrap();
                            assert_eq!(c.world.ledger.player, 0);
                        }
                    }
                }
                lost += r.lost;
                (took, career.reached, credits(career.worth(&world)), lost, slowest)
            })
            .collect();
        println!("{style:?}{}: floors lost to the bank {:.1} a career; a new city took up to {:.1} s to draw up", if keeps { ", keeping everything" } else { "" }, runs.iter().map(|r| r.3 as f64).sum::<f64>() / careers as f64, runs.iter().map(|r| r.4).fold(0.0, f64::max));
        for k in 0..rungs {
            let mut years: Vec<f64> = runs.iter().filter_map(|r| r.0.get(k).copied()).collect();
            years.sort_by(f64::total_cmp);
            let here = runs.iter().filter(|r| r.0.len() >= k && r.1 >= k).count();
            let mid = years.get(years.len() / 2).copied().unwrap_or(f64::NAN);
            println!(
                "   {:12} {:2} of {here:2} who got here reached the goal, in {mid:4.1} years ({:.1} to {:.1})",
                kinds()[k].name,
                years.len(),
                years.first().copied().unwrap_or(f64::NAN),
                years.last().copied().unwrap_or(f64::NAN)
            );
        }
        let mut stuck: Vec<String> = runs.iter().filter(|r| r.0.len() < rungs).map(|r| format!("{} {:.2}M", kinds()[r.1].name, r.2 / 1e6)).collect();
        stuck.sort();
        println!("   not finished after {years} years: {}", if stuck.is_empty() { "none".to_owned() } else { stuck.join(", ") });
    }
}
