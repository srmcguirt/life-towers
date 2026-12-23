//! Balance check: four simple property strategies played over the same history.
//!
//!   cargo run --release --example players [start-year] [years] [seed]

mod bots;

use bots::{Record, Style, turn};
use life_towers::{SimConfig, TowerWorld, credits};

fn play(style: Style, year: i32, years: u64, seed: u64) {
    let mut cfg = SimConfig::default();
    cfg.macro_cycle.start_year = year;
    cfg.world.seed = seed;
    let mut w = TowerWorld::settled(cfg, 900);
    let mut r = Record::default();
    print!("{style:?}\n   ");
    for day in 0..years * 365 {
        turn(&mut w, style, day, &mut r);
        w.check_invariants().unwrap();
        if style != Style::Idle && day % (365 * 5) == 0 {
            let p = w.portfolio();
            print!(" {}: {:.2}M ({} fl, {:.0}% let)", w.date().year, credits(w.net_worth()) / 1e6, p.floors, 100.0 * p.let_suites as f64 / p.suites.max(1) as f64);
        }
    }
    let p = w.portfolio();
    println!(
        "\n    ends {} with net worth {:.2}M: {} floors, {:.0}% let, loan {:.2}M, rent {:.0}/day, costs {:.0}/day; works {:.2}M, built {}, foreclosed {}; city {} staff, occupancy {:.0}%",
        w.date(),
        credits(w.net_worth()) / 1e6,
        p.floors,
        100.0 * p.let_suites as f64 / p.suites.max(1) as f64,
        credits(w.ledger.loan) / 1e6,
        p.rent_per_day,
        p.costs_per_day,
        r.works / 1e6,
        r.built,
        r.lost,
        w.stats.total_heads(),
        100.0 * w.stats.occupancy()
    );
}

fn main() {
    let arg = |i: usize, default: u64| std::env::args().nth(i).and_then(|a| a.parse().ok()).unwrap_or(default);
    for style in [Style::Idle, Style::Buyer, Style::Developer, Style::Careful] {
        play(style, arg(1, 1990) as i32, arg(2, 35), arg(3, 20261220));
    }
}
