//! Is it worth paying people to look after places? Several small shop buildings on lots that are made
//! up, for a careful player who does everything alone, or who hires.
//!
//!   cargo run --release --example managers -- [runs] [places]

use life_towers::city::{Lot, LotUse};
use life_towers::site::{Account, Deal, Holding, Plan, Site, Stage, Village, Who, dollars};
use rayon::prelude::*;

const YEARS: u32 = 14;

#[derive(Default)]
struct Life {
    /// What the player has made with all of them, in millions.
    gain: f64,
    lost: u32,
    /// Shops let and local support, on an average day from the first year after opening.
    full: f64,
    support: f64,
    days: f64,
    kept: u32,
    broken: u32,
}

struct Way {
    name: &'static str,
    /// Who is hired, and how many places the player keeps.
    who: Option<usize>,
    keeps: usize,
}

fn lot(k: usize) -> Lot {
    let site = Site::deep_creek();
    let data = life_towers::city::CityData::named(&site.city).unwrap();
    let near = data.local(site.at);
    let at = [near[0] + 1.5 * (k % 3) as f64, near[1] - 1.5 * (k / 3) as f64];
    let ring = vec![[0.0, 9.0], [60.0, 9.0], [60.0, 69.0], [0.0, 69.0]];
    Lot { id: format!("made up {k}"), key: 3, used_for: LotUse::Shops, hectares: 0.36, at, zone: data.zone_at(at), ring, streets: vec![("Test St".into(), vec![[-200.0, 0.0], [200.0, 0.0]])], taken: None }
}

/// The player's own work in one place, which a manager would do instead.
fn look_after(here: &mut Village) {
    let todo = |here: &Village, w: Who| here.venture.promise(w).is_some_and(|p| p.due.is_some() && p.done < p.need);
    if todo(here, Who::Street) {
        drop(here.venture.hold_market());
    }
    if todo(here, Who::College) {
        drop(here.hold_classes());
    }
    let (starter, lend) = (todo(here, Who::Center), todo(here, Who::Lender));
    if let Some(owners) = here.owners.clone() {
        let (deal, loan) = if starter { (Deal::Starter, false) } else { (Deal::Usual, lend) };
        let odds = |a| here.world.prospects(&here.with_deal(a, deal, loan));
        let best = owners.people.iter().max_by(|a, b| odds(a).total_cmp(&odds(b))).unwrap().uid;
        drop(here.take_in(best, deal, loan));
    }
}

fn live(seed: u64, places: usize, w: &Way) -> Life {
    // The school is where the money comes from, but nothing is ever built there.
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), 500 + seed);
    h.list_lots(&here, (0..places).map(lot).collect());
    for k in 0..places {
        let site = h.on_lot(&here, &lot(k)).unwrap();
        h.start(&mut here, site).unwrap();
        here.venture.revise(Plan::first(here.venture.site)).unwrap();
    }
    let mut o = Life::default();
    for _ in 0..YEARS * 365 {
        for number in 1..=places as u32 {
            h.go(&mut here, number);
            let v = &mut here.venture;
            match v.stage {
                Stage::Planning | Stage::Refused => drop(v.submit()),
                Stage::Ready => {
                    v.borrow_at_most(0.55).unwrap();
                    v.set_reserve(0.03).unwrap();
                    drop(v.close_loan());
                }
                Stage::Open => {
                    drop(v.refinance());
                    if v.opened == Some(v.day) {
                        for who in [Who::Center, Who::College] {
                            drop(v.make_promise(who));
                        }
                    }
                }
                _ => {}
            }
            if v.trouble.is_some() && v.ask_for_time().is_err() {
                let _ = v.rescue();
            }
            if number as usize > w.keeps && here.venture.has_work() {
                here.hire(w.who).unwrap();
            }
            if here.venture.managed().is_none() {
                look_after(&mut here);
            }
            let v = &here.venture;
            if v.opened.is_some_and(|d| v.day > d + 365) && v.stage == Stage::Open {
                o.full += v.shops.let_bays as f64 / v.shops.bays as f64;
                o.support += v.support;
                o.days += 1.0;
            }
        }
        h.step(&mut here);
        assert_eq!(h.imbalance(&here), 0);
    }
    for number in 1..=places as u32 {
        h.go(&mut here, number);
        for (_, text) in &here.venture.news {
            o.kept += text.starts_with("You kept your promise") as u32;
            o.broken += text.starts_with("You broke your promise") as u32;
        }
        let _ = here.sell();
    }
    h.step(&mut here);
    let all = h.projects(&here);
    o.gain = all[1..].iter().map(|v| dollars(v.venture.balance(Account::Holding) + v.venture.balance(Account::Outside) - v.venture.tax_due) / 1e6).sum();
    o.lost = all.iter().filter(|v| v.venture.stage == Stage::Lost).count() as u32;
    o
}

fn main() {
    let arg = |k: usize, or: u64| std::env::args().nth(k).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (runs, places) = (arg(1, 96), arg(2, 4) as usize);
    println!("{runs} games of {YEARS} years with {places} places");
    // Every way is played with the same luck, so what counts is the difference in each game.
    let mut alone = Vec::new();
    for w in [
        Way { name: "does it all alone      ", who: None, keeps: places },
        Way { name: "keeps 2, new for others", who: Some(0), keeps: 2 },
        Way { name: "keeps 2, experienced   ", who: Some(1), keeps: 2 },
        Way { name: "new everywhere         ", who: Some(0), keeps: 0 },
    ] {
        let all: Vec<Life> = (0..runs).into_par_iter().map(|s| live(s, places, &w)).collect();
        let gain: Vec<f64> = all.iter().map(|l| l.gain).collect();
        if alone.is_empty() {
            alone.clone_from(&gain);
        }
        let n = runs as f64;
        let more = gain.iter().zip(&alone).map(|(a, b)| a - b);
        let (mean, squares) = (more.clone().sum::<f64>() / n, more.map(|d| d * d).sum::<f64>() / n);
        let sum = |pick: fn(&Life) -> f64| all.iter().map(pick).sum::<f64>();
        println!(
            "{}  gain $M {:.2}, more than alone {mean:+.2} (give or take {:.2})  shops let {:.1}%  support {:.0}  lost {}  promises kept {} broken {}",
            w.name, gain.iter().sum::<f64>() / n, 2.0 * ((squares - mean * mean) / n).sqrt(), 100.0 * sum(|l| l.full) / sum(|l| l.days), sum(|l| l.support) / sum(|l| l.days), sum(|l| l.lost as f64), sum(|l| l.kept as f64), sum(|l| l.broken as f64)
        );
    }
}
