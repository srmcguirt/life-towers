//! Headless runner for calibration and soak testing.
//!
//!   cargo run --release --bin headless -- [ticks] [report-every] [config.toml | bench]

use life_towers::{NUM_SECTORS, Sector, SimConfig, TowerWorld, credits};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ticks: u64 = args.first().and_then(|a| a.parse().ok()).unwrap_or(600);
    let every: u64 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(20);
    let cfg = match args.get(2).map(String::as_str) {
        Some("bench") => SimConfig::benchmark_city(),
        Some(path) => SimConfig::load(std::path::Path::new(path)).unwrap_or_else(|e| {
            eprintln!("config error: {e}");
            std::process::exit(2);
        }),
        None => SimConfig::default(),
    };

    let mut world = TowerWorld::new(cfg);
    println!(
        "{} towers x {} floors x {} suites, {} built. One tick is one day.",
        world.num_towers,
        world.floors,
        world.suites_per_floor,
        world.built_count()
    );
    println!(
        "{:>8} {:>5} | {:>4} {:>4} {:>4} {:>4} {:>4} | {:>5} {:>4} {:>4} {:>3} | {:>5} {:>6} | {:>8} {:>8} {:>8} | {:>5} {:>5} {:>5} {:>4}",
        "day", "macro", "Ret", "Tech", "Fin", "Cafe", "Log", "heads", "born", "died", "mv", "occ%", "rent", "landlord", "venture", "firms$", "load", "wait", "runwy", "thin"
    );
    let (mut born, mut died, mut moved) = (0u32, 0u32, 0u32);
    let mut births_by = [0u32; NUM_SECTORS];
    let mut deaths_by = [0u32; NUM_SECTORS];
    let mut death_age = [0u64; NUM_SECTORS];
    // Everyone who reaches their 90th day of trading, with the savings they had then.
    let mut cohort: std::collections::BTreeMap<u64, (f32, u64, Option<u64>)> = Default::default();
    let started = std::time::Instant::now();
    for _ in 0..ticks {
        let before: Vec<u64> = if world.pop.is_empty() { Vec::new() } else { world.pop.uid.clone() };
        world.step();
        let alive: std::collections::HashSet<u64> = world.pop.uid.iter().copied().collect();
        for uid in before.iter().filter(|u| !alive.contains(u)) {
            if let Some(entry) = cohort.get_mut(uid) {
                entry.2 = Some(world.tick);
            }
        }
        for i in 0..world.pop.len() {
            if world.pop.days_open[i] == 90 {
                cohort.insert(world.pop.uid[i], (world.pop.runway_days(i), world.tick, None));
            }
        }
        let s = &world.stats;
        born += s.births.iter().sum::<u32>();
        died += s.deaths.iter().sum::<u32>();
        moved += s.relocations;
        for k in 0..NUM_SECTORS {
            births_by[k] += s.births[k];
            deaths_by[k] += s.deaths[k];
            death_age[k] += s.death_age_sum[k] as u64;
        }
        if std::env::var_os("TRACE").is_some() && world.tick % every == 0 {
            let p = &world.pop;
            for i in 0..p.len().min(40) {
                let (t, f, x) = world.coords(p.suite_idx[i] as usize);
                println!(
                    "    #{:<4} {:<14} t{} f{:<2} x{:<2} heads {:>3} age {:>3} cash {:>8.1} rev {:>7.1} profit {:>7.1} capacity {:>6.1} load {:>5.2} rent {:>5.1} inputs {:.2}",
                    p.uid[i],
                    p.sector[i].name(),
                    t,
                    f,
                    x,
                    p.headcount[i],
                    p.days_open[i],
                    credits(p.cash_reserve[i]),
                    credits(p.last_revenue[i]),
                    credits(p.last_profit[i]),
                    p.supply[i],
                    p.load_factor[i],
                    world.rent_at(p.suite_idx[i] as usize),
                    p.input_fill[i]
                );
            }
        }
        if world.tick % every == 0 {
            if let Err(v) = world.check_invariants() {
                eprintln!("INVARIANT VIOLATION at tick {}: {v:?}", world.tick);
                std::process::exit(1);
            }
            println!(
                "{:>8} {:>5.2} | {:>4} {:>4} {:>4} {:>4} {:>4} | {:>5} {:>4} {:>4} {:>3} | {:>5.1} {:>6.1} | {:>8.0} {:>8.0} {:>8.0} | {:>5.2} {:>5.2} {:>5.0} {:>4}",
                format!("{} {}", world.date().month_name(), world.date().year),
                s.macro_multiplier,
                s.firms[0],
                s.firms[1],
                s.firms[2],
                s.firms[3],
                s.firms[4],
                s.total_heads(),
                born,
                died,
                moved,
                100.0 * s.occupancy(),
                s.mean_rent,
                credits(s.landlord),
                credits(s.vc_pool),
                credits(s.firm_cash),
                s.max_elevator_load,
                s.max_wait,
                s.median_runway,
                s.thin_runway
            );
            (born, died, moved) = (0, 0, 0);
        }
    }
    let elapsed = started.elapsed();
    let s = &world.stats;
    println!("\n{} ticks in {:.2?} ({:.1} us/tick)", ticks, elapsed, elapsed.as_micros() as f64 / ticks as f64);
    let per = |k: usize| world.phase_nanos[k] as f64 / 1000.0 / ticks as f64;
    println!(
        "phases: emit+travel {:.1} us, sense {:.1} us, auction {:.1} us, commit {:.1} us",
        per(0), per(1), per(2), per(3)
    );
    println!("served / demanded per sector in the last tick:");
    for k in 0..NUM_SECTORS {
        println!(
            "  {:<16} {:>8.1} / {:>8.1}  ({:>3.0}%)  revenue {:>8.1}",
            Sector::from_idx(k).name(),
            s.served[k],
            s.demand[k],
            if s.demand[k] > 0.0 { 100.0 * s.served[k] / s.demand[k] } else { 0.0 },
            credits(s.revenue[k])
        );
    }
    println!("per tower: built / occupied / commuters / elevator load:");
    for t in 0..world.num_towers.min(12) {
        let occupied: u32 = (0..world.floors).map(|f| world.floor_occupied[t * world.floors + f] as u32).sum();
        println!(
            "  tower {:<2} {:>5} / {:>5} / {:>6} / {:>5.2}",
            t, world.tower_built[t], occupied, world.tower_commuters[t], world.elevators[t].load
        );
    }
    println!("births / deaths / mean age at death, whole run:");
    for k in 0..NUM_SECTORS {
        println!(
            "  {:<16} {:>5} / {:>5} / {:>6.1} days   alive {:>3}, mean heads {:>5.1}",
            Sector::from_idx(k).name(),
            births_by[k],
            deaths_by[k],
            if deaths_by[k] > 0 { death_age[k] as f64 / deaths_by[k] as f64 } else { 0.0 },
            s.firms[k],
            if s.firms[k] > 0 { s.heads[k] as f64 / s.firms[k] as f64 } else { 0.0 }
        );
    }
    println!("savings at 90 days of trading, and who failed within the following two years:");
    let mut watched: Vec<(f32, bool)> =
        cohort.values().filter(|c| c.1 + 730 <= world.tick).map(|c| (c.0, c.2.is_some_and(|d| d <= c.1 + 730))).collect();
    watched.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (name, part) in ["least saved", "middle", "most saved"].iter().zip(watched.chunks(watched.len().div_ceil(3).max(1))) {
        println!(
            "  {:<12} {:>4} firms, runway {:>4.0} to {:>4.0} days: {:>3.0}% failed",
            name,
            part.len(),
            part[0].0,
            part[part.len() - 1].0,
            100.0 * part.iter().filter(|p| p.1).count() as f32 / part.len() as f32
        );
    }
    println!(
        "commute {:.1} min mean, wages {:.0}, goods {:.0}, owner draw {:.0}, dividends {:.0}, surprise bills {:.0} in the last day",
        s.mean_commute, credits(s.wages_paid), credits(s.goods_bought), credits(s.owner_draw), credits(s.dividends), credits(s.shocks)
    );
    println!(
        "mean traits: efficiency {:.3}, capacity {:.3}, rent tolerance {:.3}, savings rate {:.3}",
        s.mean_efficiency, s.mean_capacity_factor, s.mean_rent_tolerance, s.mean_savings_rate
    );
    println!("money imbalance: {} cents", world.ledger.imbalance(world.firm_cash_total()));
}
