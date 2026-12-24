//! Finds the local economy's settings that give Deep Creek its real shop rents and vacancy.
//!
//!   cargo run --release --example deep_creek_rents -- 2.6 0.3 3.0 0.4 ...   (rent and demand, in pairs)

use life_towers::site::{Holding, Plan, Site, Stage};

fn main() {
    let args: Vec<f32> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    for pair in args.chunks(2) {
        let mut site = Site::deep_creek().clone();
        (site.economy.rent, site.economy.demand) = (pair[0], pair[1]);
        let site: &'static Site = Box::leak(Box::new(site));
        for (name, plan) in [("cleared, 3 buildings", Plan { buildings: 3, townhomes: 0, ..Plan::default() }), ("school, 1 building", Plan { keep_school: true, buildings: 1, ..Plan::default() })] {
            let (mut early, mut late, mut around, mut n, mut failed, mut firms) = ([0.0; 2], [0.0; 2], [0.0; 2], 0.0, 0.0, 0.0);
            for seed in 0..8 {
                let (mut h, mut g) = Holding::begin(site, seed);
                g.venture.revise(plan).unwrap();
                g.venture.stage = Stage::Ready;
                g.venture.close_loan().unwrap();
                while g.venture.opened.is_none() {
                    h.step(&mut g);
                }
                for day in 0..3650 {
                    h.step(&mut g);
                    if day == 400 || (day > 1000 && day % 100 == 0) {
                        let p = g.world.portfolio();
                        let share = p.let_suites as f64 / p.suites as f64;
                        // In the prices of the first day, like the rent it is compared with.
                        let rent = g.per_foot((100.0 * p.rent_per_day) as i64, p.let_suites.max(1) as usize) / g.venture.rent_level();
                        if day == 400 {
                            early[0] += share / 8.0;
                            early[1] += rent / 8.0;
                        } else {
                            late[0] += share;
                            late[1] += rent;
                            let slots = 6..10;
                            around[0] += slots.clone().map(|s| g.world.floor_occupied[s] as f64).sum::<f64>() / 32.0;
                            around[1] += slots.map(|s| g.world.floor_rent[s] as f64).sum::<f64>() / 4.0 * 20.0 * 365.0 / 1500.0;
                            n += 1.0;
                        }
                    }
                    failed += g.world.stats.deaths.iter().sum::<u32>() as f64;
                    firms += g.world.pop.len() as f64;
                }
            }
            println!("rent {:4.1} demand {:4.2}  {name:21} after a year {:3.0}% at ${:4.1}   later {:3.0}% at ${:4.1}   shops around {:3.0}% at ${:4.1}   {:4.1}% of businesses close a year", pair[0], pair[1], 100.0 * early[0], early[1], 100.0 * late[0] / n, late[1] / n, 100.0 * around[0] / n, around[1] / n, 36500.0 * failed / firms);
        }
    }
}
