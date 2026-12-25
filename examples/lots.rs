//! What could be built on every empty lot of a city, and how it turns out: who loses their project,
//! and what the player makes. Needs the list from `tools/make_city.py --lots`, or a city made by
//! `examples/find_city.rs`.
//!
//!   cargo run --release --example lots -- [lots to play out] [city]

use std::collections::BTreeMap;
use std::path::Path;

use life_towers::city::{City, CityData, LotUse};
use life_towers::live;
use life_towers::site::venture::Account;
use life_towers::site::{Holding, Plan, Site, Stage, dollars};
use rayon::prelude::*;

const YEARS: u32 = 16;

fn main() {
    let tries: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(96);
    let slug = &std::env::args().nth(2).unwrap_or_else(|| Site::deep_creek().city.clone());
    live::look_in(Path::new(live::HOME));
    let mut city = City::new(CityData::named(slug).expect("a city that comes with the game or was found"), 1);
    city.lots = city.data.lots(&Path::new(live::HOME).join(slug).join("lots.csv")).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    let started = std::time::Instant::now();
    let sites: Vec<_> = city.lots.par_iter().map(|l| (l.used_for, Site::on_lot(slug, &city, l))).collect();
    println!("{} lots looked at in {:.1} s", sites.len(), started.elapsed().as_secs_f64());
    for kind in [LotUse::Shops, LotUse::Homes] {
        let mut why: BTreeMap<String, u32> = BTreeMap::new();
        let mut size: BTreeMap<u32, u32> = BTreeMap::new();
        for (_, s) in sites.iter().filter(|s| s.0 == kind) {
            match s {
                Ok(s) => *size.entry(if kind == LotUse::Shops { s.shops.most } else { s.townhomes.most.div_ceil(6) * 6 }).or_default() += 1,
                Err(no) => *why.entry(no.to_string()).or_default() += 1,
            }
        }
        println!("{kind:?}: fits, by {} {size:?}; does not: {why:?}", if kind == LotUse::Shops { "buildings" } else { "homes up to" });
        let good: Vec<&Site> = sites.iter().filter(|s| s.0 == kind).filter_map(|s| s.1.as_ref().ok()).collect();
        if good.is_empty() {
            continue;
        }
        let spread = |name: &str, f: &dyn Fn(&Site) -> f64| {
            let mut all: Vec<f64> = good.iter().map(|s| f(s)).collect();
            all.sort_by(f64::total_cmp);
            let at = |q: f64| all[(q * (all.len() - 1) as f64) as usize];
            println!("  {name:24} {:10.2} {:10.2} {:10.2} {:10.2} {:10.2}", at(0.0), at(0.1), at(0.5), at(0.9), at(1.0));
        };
        let full = |s: &Site| Plan { buildings: 3, townhomes: 99, ..Plan::default() }.sensible(s);
        spread("acres", &|s| s.land.acres);
        spread("land, $M", &|s| s.land.price / 1e6);
        spread("whole project, $M", &|s| dollars(full(s).budget(s).total()) / 1e6);
        spread(if kind == LotUse::Shops { "rent per sq ft" } else { "price of a home, $K" }, &|s| if kind == LotUse::Shops { s.shops.rent } else { s.townhomes.price / 1e3 });
        for careful in [false, true] {
            let step = (good.len() / tries.max(1)).max(1);
            let mut all: Vec<(f64, bool, bool)> = good.par_iter().step_by(step).enumerate().map(|(k, s)| live(s, 700 + k as u64, careful)).collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            println!(
                "  {}: lost {} of {}, never opened {}; the player gains ${:+.2}M [{:+.2} {:+.2}]",
                if careful { "careful     " } else { "borrows most" }, all.iter().filter(|l| l.1).count(), all.len(), all.iter().filter(|l| l.2).count(),
                all[all.len() / 2].0, all[all.len() / 10].0, all[all.len() * 9 / 10].0
            );
        }
    }
}

/// Build as much as fits, keep it for ten years and sell.
fn live(site: &Site, seed: u64, careful: bool) -> (f64, bool, bool) {
    let site: &'static Site = Box::leak(Box::new(site.clone()));
    let (mut h, mut g) = Holding::begin(site, seed);
    let cash = g.venture.balance(Account::Holding);
    g.venture.revise(Plan { buildings: 3, townhomes: 99, ..Plan::default() }).unwrap();
    for _ in 0..YEARS * 365 {
        let v = &mut g.venture;
        match v.stage {
            Stage::Planning => drop(v.submit()),
            Stage::Ready => {
                if careful {
                    v.borrow_at_most(0.55).unwrap();
                    v.set_reserve(0.03).unwrap();
                }
                drop(v.close_loan());
            }
            Stage::Open => drop(v.refinance()),
            _ => {}
        }
        if v.trouble.is_some() && v.ask_for_time().is_err() {
            let _ = v.rescue();
        }
        h.step(&mut g);
        assert_eq!(h.imbalance(&g), 0);
    }
    let _ = g.sell();
    h.step(&mut g);
    (dollars(g.venture.balance(Account::Holding) - g.venture.tax_due - cash) / 1e6, g.venture.stage == Stage::Lost, g.venture.opened.is_none())
}
