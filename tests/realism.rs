//! Does the city behave like the published figures say it should? These run whole decades of
//! several cities, so they are slow without `--release`.

use life_towers::career::{kinds, typical};
use life_towers::{Kind, SimConfig, TowerWorld, Traits};
use std::collections::HashMap;

fn city(seed: u64) -> TowerWorld {
    let mut cfg = SimConfig::default();
    cfg.world.seed = seed;
    TowerWorld::settled(cfg, 900)
}

/// US Bureau of Labor Statistics: 79% of new establishments last a year, 49% five, 34% ten.
#[test]
fn new_businesses_last_about_as_long_as_in_the_us() {
    let (mut born, mut alive) = (0, [0; 3]);
    for seed in 0..10 {
        let mut w = city(500 + seed);
        let mut since: HashMap<u64, u64> = HashMap::new();
        let mut next = w.next_uid;
        for day in 0..22 * 365 {
            w.step();
            if day < 12 * 365 {
                since.extend((next..w.next_uid).filter(|&u| w.firm_by_uid(u).is_some()).map(|u| (u, day)));
            }
            next = w.next_uid;
            for (k, years) in [1, 5, 10].into_iter().enumerate() {
                alive[k] += since.iter().filter(|&(&u, &d)| day - d == years * 365 && w.firm_by_uid(u).is_some()).count();
            }
        }
        born += since.len();
    }
    let share = alive.map(|n| 100.0 * n as f64 / born as f64);
    println!("{born} founded; still open after 1, 5, 10 years: {share:.0?}");
    for (got, us) in share.into_iter().zip([79.1, 49.1, 34.0]) {
        assert!((got - us).abs() < 9.0, "{share:?}");
    }
}

/// Reset half the businesses of an evolved city to ordinary traits: they should do worse.
#[test]
fn evolved_traits_are_fitter() {
    let (mut n, mut left) = ([0.0; 2], [0.0; 2]);
    for seed in 0..8 {
        let mut w = city(600 + seed);
        w.run(30 * 365);
        w.cfg.evolution.learning = 0.0;
        let group: Vec<(u64, usize)> = w.pop.uid.iter().map(|&u| (u, (u % 2) as usize)).collect();
        for &(uid, reset) in &group {
            n[reset] += 1.0;
            if reset == 1 {
                let i = w.firm_by_uid(uid).unwrap();
                w.pop.set_traits(i, Traits::BASELINE);
            }
        }
        w.run(5 * 365);
        for (uid, reset) in group {
            left[reset] += w.firm_by_uid(uid).is_some() as u8 as f64;
        }
        w.check_invariants().unwrap();
    }
    let (evolved, ordinary) = (left[0] / n[0], left[1] / n[1]);
    println!("still there after five years: {:.0}% evolved, {:.0}% ordinary", 100.0 * evolved, 100.0 * ordinary);
    assert!(evolved > ordinary + 0.05);
}

/// Nobody opens on a plan that runs out of money, however careful or careless they are.
#[test]
fn founders_need_a_plan_for_the_first_year() {
    let mut w = city(7);
    for _ in 0..200 {
        w.step();
        for it in w.last_intents().1 {
            let (v, s) = (it.target_suite as usize, it.sector.idx());
            assert!(it.projected_margin > 0.0);
            assert!(it.capital > 0, "no money behind {:?} at {v}", it.sector);
            assert!(w.expected_margin(v, s, 0.0) > 0.0);
        }
    }
    // The more careful the founder, the more money they want behind them.
    let terms = |v: usize| w.standard_terms(v, 1);
    let v = (0..w.total_suites()).find(|&v| w.lettable(v) && w.first_year_plan(v, 1, &terms(v), 1.0).is_some()).expect("an office a tech firm could make work");
    assert!(w.first_year_plan(v, 1, &terms(v), 0.2) < w.first_year_plan(v, 1, &terms(v), 1.0));
}

/// The estimate on an applicant's card has to mean what it says, in every kind of place.
#[test]
fn forecasts_come_true_about_as_often_as_they_say() {
    for (rung, kind) in kinds().iter().enumerate() {
        let (mut said, mut n) = ([0.0; 2], [0.0; 2]);
        let mut came_true = [0.0; 2];
        for seed in 0..[60, 24, 12, 4][rung] {
            let mut w = TowerWorld::settled(typical(rung, 800 + seed), 900);
            w.sandbox = true;
            for slot in (0..w.floor_built.len()).filter(|s| w.floor_built[*s] > 0).take(8).collect::<Vec<_>>() {
                let _ = w.buy_floor(slot);
            }
            w.sandbox = false;
            w.set_player_cash(5_000_000_00);
            let mut taken: Vec<(u64, u64, f64)> = Vec::new();
            for day in 0..12 * 365u64 {
                w.step();
                if day < 11 * 365 - 1 && day % 5 == 0 && let Some(a) = w.applicants.iter().find(|a| a.kind != Kind::Established).cloned() {
                    let p = w.prospects(&a);
                    if w.accept(a.uid).is_ok() {
                        taken.push((a.uid, day, p));
                    }
                }
                for &(uid, since, p) in &taken {
                    if day - since == 365 {
                        let half = (p > 0.8) as usize;
                        n[half] += 1.0;
                        said[half] += p;
                        came_true[half] += w.firm_by_uid(uid).is_some() as u8 as f64;
                    }
                }
            }
        }
        for k in 0..2 {
            let (p, y) = (said[k] / n[k], came_true[k] / n[k]);
            println!("{}: forecast {:.0}%, came true {:.0}% ({} tenants)", kind.name, 100.0 * p, 100.0 * y, n[k]);
            assert!((p - y).abs() < 0.12, "{}: forecast {p}, came true {y}", kind.name);
        }
        assert!(came_true[1] / n[1] > came_true[0] / n[0]);
    }
}
