//! How the Deep Creek project turns out: forecasts for several plans, and whole lives of each
//! with votes, trouble, recessions and simulated tenants.
//!
//!   cargo run --release --example deep_creek -- [runs]

use life_towers::site::{Holding, Plan, Site, Stage, Venture, dollars};

fn main() {
    let runs: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(12);
    let site = Site::deep_creek();
    let base = Plan::default();
    let plans = [
        ("Clear it, 2 buildings, 30 homes", base),
        ("  the same, land for $1 and park paid", Plan { free_land: true, city_park: true, ..base }),
        ("  the same, 41 homes", Plan { townhomes: 41, ..base }),
        ("  41 homes, 3 buildings, no flats", Plan { townhomes: 41, buildings: 3, flats: false, ..base }),
        ("Keep the school, 2 buildings, 30 homes", Plan { keep_school: true, ..base }),
        ("  the same, no flats", Plan { keep_school: true, flats: false, ..base }),
        ("  school alone, 30 homes", Plan { keep_school: true, buildings: 1, ..base }),
        ("  school alone, 41 homes, $1, park paid", Plan { keep_school: true, buildings: 1, townhomes: 41, free_land: true, city_park: true, ..base }),
        ("  the same with chains", Plan { keep_school: true, buildings: 1, townhomes: 41, free_land: true, city_park: true, local_first: false, ..base }),
    ];
    let m = |x: i64| dollars(x) / 1e6;
    let years = |d: Option<u32>| d.map_or("  - ".into(), |d| format!("{:4.1}", d as f64 / 365.0));
    let pc = |x: Option<f64>| x.map_or("   - ".into(), |x| format!("{:+5.1}%", 100.0 * x));
    println!("{:40} open  fit welcome vote  cost worth | in   out | opens rent paid back | inv    you", "Plan");
    for (name, p) in plans {
        let mut v = Venture::new(site, 1);
        v.plan = p;
        v.support = p.welcome(site);
        let o = v.outlook(p);
        println!(
            "{name:40} {:3.0}% {:4.0} {:4.0}   {:3.0}% {:5.1} {:5.1} | {:4.2} {:5.2} | {} {} {} {} | {} {}{}",
            100.0 * p.open_space(site), p.fit(site), p.welcome(site), 100.0 * v.vote_odds(), m(o.cost), m(o.worth), m(o.player_in), m(o.player_out),
            years(o.opened), years(o.first_rent), years(o.first_payout), years(o.money_back), pc(o.investor_return), pc(o.player_return), if o.lost { " LOST" } else { "" }
        );
    }
    println!("\nIn a hundred slumps around the building work:");
    for (name, p) in plans {
        for (how, borrow, aside) in [("bank's offer", 1.0, 0.0), ("borrow 55%, keep 3%", 0.55, 0.03)] {
            let mut v = Venture::new(site, 1);
            v.plan = p;
            v.support = p.welcome(site);
            v.borrow_at_most(borrow).unwrap();
            v.set_reserve(aside).unwrap();
            let o = v.slump_odds(p);
            println!("{name:40} {how:20} lost {:3}  added money {:3}  you usually end up {:+5.2}, in the worst tenth {:+5.2} or less", o.lost, o.added, m(o.typical), m(o.bad));
        }
    }
    println!("\nPlayed out {runs} times each, selling ten years after opening:");
    for (name, p) in plans {
        let (mut lost, mut sold, mut refused, mut gain, mut let_share, mut rent, mut n, mut never) = (0, 0, 0, Vec::new(), 0.0, 0.0, 0.0, 0);
        for seed in 0..runs {
            let (mut h, mut g) = Holding::begin(site, 100 + seed);
            g.venture.revise(p).unwrap();
            for _ in 0..3 {
                let _ = g.venture.meet();
            }
            for _ in 0..30 * 365 {
                match g.venture.stage {
                    Stage::Planning | Stage::Refused => drop(g.venture.submit()),
                    Stage::Ready => drop(g.venture.close_loan()),
                    Stage::Open => {
                        let _ = g.venture.refinance();
                        let age = g.venture.day - g.venture.opened.unwrap();
                        if age > 730 && age % 90 == 0 {
                            let p = g.world.portfolio();
                            let_share += p.let_suites as f64 / p.suites as f64;
                            rent += p.rent_per_day * site.economy.credit * 365.0 / (p.let_suites.max(1) as f64 * site.shops.bay);
                            n += 1.0;
                        }
                        if age >= 3650 {
                            drop(g.sell());
                        }
                    }
                    Stage::Sold | Stage::Lost => break,
                    _ => {}
                }
                h.step(&mut g);
                assert_eq!(g.venture.imbalance(), 0);
            }
            refused += g.venture.news.iter().filter(|n| n.1.contains("voted no")).count();
            match g.venture.stage {
                Stage::Sold => sold += 1,
                Stage::Lost => lost += 1,
                _ => never += 1,
            }
            gain.push(m(g.venture.months.last().unwrap().player));
        }
        gain.sort_by(f64::total_cmp);
        println!("{name:40} sold {sold:2}  lost {lost:2}  stuck {never:2}  refused {refused:2}  shops {:3.0}% let at ${:4.1}/sq ft in first-day prices  you gain {:+5.2} ({:+5.2} to {:+5.2})", 100.0 * let_share / n, rent / n, gain[gain.len() / 2], gain[0], gain[gain.len() - 1]);
    }
}
