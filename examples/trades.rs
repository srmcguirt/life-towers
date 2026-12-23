//! Every trade next to published US figures: where the sales go, sales and pay per worker,
//! and how long new businesses last.
//!
//!   cargo run --release --example trades [cities] [key=v,v,v,v,v ...]
//!
//! Targets. Survival: BLS Business Employment Dynamics, table 7 (data/us_survival.csv).
//! Shares of sales, sales and pay per worker: Economic Census 2022, Census annual surveys of
//! retail and services (2007 detail), IRS sole proprietors 2022 and restaurant association
//! medians for 2024, as summarised in data/us_trades.csv. A worker in the game is a full
//! position, eight hours every day, so sales and pay are compared per hour worked.

use life_towers::{NUM_SECTORS, Sector, SimConfig, TowerWorld, credits};
use rayon::prelude::*;
use std::collections::HashMap;

#[derive(Default, Clone)]
struct Tally {
    sales: f64,
    pay: f64,
    goods: f64,
    rent: f64,
    profit: f64,
    heads: f64,
    firms: f64,
    born: f64,
    alive: [f64; 4],
    demand: f64,
    supply: f64,
    /// Failures and firm-days, in recessions and out of them.
    bad: [f64; 2],
    good: [f64; 2],
}

/// Other cities than the ones the settings were fitted on, which were 4000 to 4023.
const FIRST_SEED: u64 = 7000;
const AGES: [u64; 4] = [1, 3, 5, 10];

fn numbers(file: &str) -> Vec<Vec<f64>> {
    std::fs::read_to_string(file).unwrap().lines().filter(|l| !l.starts_with('#')).skip(1).map(|l| l.split(',').skip(2).map(|x| x.parse().unwrap()).collect()).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cities: u64 = args.iter().find_map(|a| a.parse().ok()).unwrap_or(16);
    let years = 34u64;
    let runs: Vec<(Vec<Tally>, f64)> = (0..cities)
        .into_par_iter()
        .map(|seed| {
            let mut cfg = SimConfig::default();
            cfg.world.seed = FIRST_SEED + seed;
            // `place=0` to `place=3` looks at one kind of place from the career instead.
            if let Some(rung) = args.iter().find_map(|a| a.strip_prefix("place=")?.parse::<usize>().ok()) {
                cfg = life_towers::career::typical(rung, FIRST_SEED + seed);
            }
            for (k, v) in args.iter().filter_map(|a| a.split_once('=')).filter(|a| a.0 != "place") {
                let v: Vec<f32> = v.split(',').map(|x| x.parse().unwrap()).collect();
                let all = || -> [f32; NUM_SECTORS] { v.clone().try_into().expect("one value per trade") };
                match k {
                    "risk" => cfg.sectors.risk = all(),
                    "wage" => cfg.sectors.wage = all(),
                    "output" => cfg.sectors.output_per_head = all(),
                    "running" => cfg.sectors.running_costs = all(),
                    "goods" => cfg.sectors.cogs_share = all(),
                    "demand" => cfg.sectors.external_demand = all(),
                    "seed" => cfg.sectors.seed_capital = all(),
                    "visit" => cfg.sectors.spend_per_visit = all(),
                    "shock_days" => cfg.firm.shock_days = v[0],
                    "cushion" => cfg.birth.first_year_cushion = v[0],
                    "reserve" => cfg.firm.reserve_days = v[0],
                    "founding" => cfg.birth.founding_rate = v[0],
                    "staff" => cfg.sectors.startup_headcount = all().map(|x| x as u16),
                    "careful" => cfg.firm.careful_days = v[0] as u32,
                    "stress" => cfg.birth.stress = v[0],
                    "prudence" => cfg.birth.least_prudence = v[0],
                    "min_margin" => cfg.birth.min_margin = v[0],
                    _ => panic!("unknown setting {k}"),
                }
            }
            let mut w = TowerWorld::settled(cfg, 900);
            let mut t = vec![Tally::default(); NUM_SECTORS];
            let mut since: HashMap<u64, (u64, usize)> = HashMap::new();
            let (mut next, mut let_share) = (w.next_uid, 0.0);
            for day in 0..years * 365 {
                w.step();
                let_share += w.stats.occupancy() as f64 / (years * 365) as f64;
                for a in 0..NUM_SECTORS {
                    let here: Vec<usize> = (0..w.pop.len()).filter(|&i| w.pop.sector[i].idx() == a).collect();
                    t[a].demand += w.stats.demand[a] as f64;
                    t[a].supply += here.iter().map(|&i| w.pop.supply[i] as f64).sum::<f64>();
                    let slot = if w.cycle.sector_phase[a] == life_towers::Phase::Recession { &mut t[a].bad } else { &mut t[a].good };
                    slot[0] += w.stats.deaths[a] as f64;
                    slot[1] += here.len() as f64;
                }
                for i in 0..w.pop.len() {
                    if w.pop.days_open[i] < 365 {
                        continue;
                    }
                    let (a, h) = (w.pop.sector[i].idx(), w.pop.headcount[i] as f64);
                    let s = &w.cfg.sectors;
                    let sales = credits(w.pop.last_revenue[i]);
                    let x = &mut t[a];
                    x.sales += sales;
                    x.goods += sales * s.cogs_share[a] as f64;
                    x.pay += h * s.wage[a] as f64 * (w.pop.capacity_factor[i] / w.pop.efficiency[i]) as f64;
                    x.rent += credits(w.rent_today(i));
                    x.profit += credits(w.pop.last_profit[i]);
                    x.heads += h;
                    x.firms += 1.0;
                }
                if day < (years - 11) * 365 {
                    for u in next..w.next_uid {
                        if let Some(i) = w.firm_by_uid(u) {
                            since.insert(u, (day, w.pop.sector[i].idx()));
                            t[w.pop.sector[i].idx()].born += 1.0;
                        }
                    }
                    next = w.next_uid;
                }
                for (&u, &(d, a)) in &since {
                    if let Some(k) = AGES.iter().position(|&y| day - d == y * 365) && w.firm_by_uid(u).is_some() {
                        t[a].alive[k] += 1.0;
                    }
                }
            }
            w.check_invariants().unwrap();
            (t, let_share)
        })
        .collect();
    let (real, last) = (numbers("data/us_trades.csv"), numbers("data/us_survival.csv"));
    let total = |a: usize, f: &dyn Fn(&Tally) -> f64| runs.iter().map(|(t, _)| f(&t[a])).sum::<f64>();
    println!("{cities} cities, {years} years, {:.0}% let. Each cell: game / US", 100.0 * runs.iter().map(|r| r.1).sum::<f64>() / cities as f64);
    println!("{:22} {:>9} {:>9} {:>9} {:>9} {:>9} {:>11} {:>11}  still open after 1, 3, 5, 10 years", "% of sales", "goods", "pay", "rent", "other", "profit", "sales/hour", "pay/hour");
    // Dollars per credit, from sales per hour.
    let hourly = |a: usize, f: &dyn Fn(&Tally) -> f64| total(a, f) / total(a, &|t| t.heads) / 8.0;
    let rates: Vec<f64> = (0..NUM_SECTORS).filter(|&a| total(a, &|t| t.heads) > 0.0).map(|a| real[a][5] / hourly(a, &|t| t.sales)).collect();
    let dollars = rates.iter().sum::<f64>() / rates.len() as f64;
    let (mut born, mut alive) = (0.0, [0.0; 4]);
    for a in 0..NUM_SECTORS {
        let sales = total(a, &|t| t.sales);
        let pc = |f: &dyn Fn(&Tally) -> f64| 100.0 * total(a, f) / sales;
        let (goods, pay, rent, profit) = (pc(&|t| t.goods), pc(&|t| t.pay), pc(&|t| t.rent), pc(&|t| t.profit));
        let r = &real[a];
        let cell = |x: f64, y: f64| format!("{x:.0}/{y:.0}");
        let b = total(a, &|t| t.born);
        born += b;
        let survive: Vec<String> = (0..4)
            .map(|k| {
                let n = total(a, &|t| t.alive[k]);
                alive[k] += n;
                format!("{:.0}/{:.0}", 100.0 * n / b, last[a + 1][k])
            })
            .collect();
        println!(
            "{:22} {:>9} {:>9} {:>9} {:>9} {:>9} {:>11} {:>11}  {}  ({b:.0} founded, {:.1} open, {:.0} staff each, demand {:.2} of supply, failures a year {:.1}% in its slumps, {:.1}% otherwise)",
            Sector::from_idx(a).name(),
            cell(goods, r[0]),
            cell(pay, r[1]),
            format!("{rent:.1}/{:.1}", r[2]),
            cell(100.0 - goods - pay - rent - profit, r[3]),
            cell(profit, r[4]),
            cell(dollars * hourly(a, &|t| t.sales), r[5]),
            cell(dollars * hourly(a, &|t| t.pay), r[5] * r[1] / 100.0),
            survive.join(" "),
            total(a, &|t| t.firms) / (years * 365 * cities) as f64,
            total(a, &|t| t.heads) / total(a, &|t| t.firms),
            total(a, &|t| t.demand) / total(a, &|t| t.supply),
            36500.0 * total(a, &|t| t.bad[0]) / total(a, &|t| t.bad[1]),
            36500.0 * total(a, &|t| t.good[0]) / total(a, &|t| t.good[1]),
        );
    }
    println!("All trades: {} (US {}). A credit is about ${dollars:.0}.", alive.map(|n| format!("{:.0}", 100.0 * n / born)).join(" "), last[0].iter().map(|x| format!("{x:.0}")).collect::<Vec<_>>().join(" "));
}
