//! Buildings for other companies: what is on offer in each city, how each contract turns out, and
//! whether a player who starts small does better with such jobs or without.
//!
//!   cargo run --release --example jobs -- [runs] [years]

use std::path::Path;

use life_towers::city::CityData;
use life_towers::live;
use life_towers::site::jobs::Kind;
use life_towers::site::{Account, Contract, Holding, JobOdds, Offer, Site, Stage, Village, dollars};
use rayon::prelude::*;

const CITIES: [&str; 6] = ["pea-ridge-ar", "leland-nc", "palm-coast-fl", "chesapeake-va", "durham-nc", "auckland-nz"];

fn mid(mut x: Vec<f64>) -> String {
    x.sort_by(f64::total_cmp);
    if x.is_empty() { "-".to_owned() } else { format!("{:.2} [{:.2} {:.2}]", x[x.len() / 2], x[x.len() / 10], x[x.len() * 9 / 10]) }
}

/// Everything that is offered in a city in ten years, and how it would turn out.
fn market(city: &str, games: u64) {
    let all: Vec<(Offer, Vec<(Contract, JobOdds)>)> = (0..games).into_par_iter().flat_map_iter(|seed| {
        let (mut h, mut here) = Holding::begin(Site::corner_lot(), 7000 + seed);
        h.open(&here, city, || CityData::named(city).map(|d| d.lots(&Path::new(live::HOME).join(city).join("lots.csv")).unwrap_or_default()).unwrap_or_default());
        let mut all: Vec<Offer> = Vec::new();
        let mut odds = Vec::new();
        for _ in 0..10 * 12 {
            for o in h.job_offers(&here, city) {
                if !all.contains(&o) {
                    odds.push((o.clone(), Contract::ALL.into_iter().filter(|&c| o.has(h.jobs.rules, c)).map(|c| (c, h.job_odds(&here, &o, c))).collect()));
                    all.push(o);
                }
            }
            (0..30).for_each(|_| drop(h.step(&mut here)));
        }
        odds
    }).collect();
    let n = all.len().max(1) as f64;
    let kinds: Vec<String> = Kind::ALL.iter().map(|&k| format!("{} {:.0}%", k.name(), 100.0 * all.iter().filter(|o| o.0.kind == k).count() as f64 / n)).collect();
    let of = |f: &dyn Fn(&Offer) -> f64| mid(all.iter().map(|o| f(&o.0)).collect());
    println!("{city}: {:.1} offers a year;  {};  on listed lots {:.0}%", n / games as f64 / 10.0, kinds.join(", "), 100.0 * all.iter().filter(|o| o.0.lot.is_some()).count() as f64 / n);
    println!("    1,000 sq ft {};  cost $M {};  land $M {};  fee $k {};  days {}", of(&|o| o.size / 1e3), of(&|o| dollars(o.cost) / 1e6), of(&|o| dollars(o.land) / 1e6), of(&|o| dollars(o.fee) / 1e3), of(&|o| o.days as f64));
    for c in Contract::ALL {
        let odds: Vec<(&Offer, &JobOdds)> = all.iter().flat_map(|(o, all)| all.iter().filter(|x| x.0 == c).map(move |x| (o, &x.1))).collect();
        let of = |f: &dyn Fn(&(&Offer, &JobOdds)) -> f64| mid(odds.iter().map(f).collect());
        let mean = |f: &dyn Fn(&JobOdds) -> u32| odds.iter().map(|o| f(o.1) as f64).sum::<f64>() / odds.len().max(1) as f64;
        println!(
            "    {:<17} offered {:>3.0}%;  usual $k {};  worst tenth {};  best tenth {};  over {} years;  loses {:.0}%, late {:.0}%, closes first {:.0}%",
            c.name(), 100.0 * odds.len() as f64 / n, of(&|o| dollars(o.1.typical) / 1e3), of(&|o| dollars(o.1.bad) / 1e3), of(&|o| dollars(o.1.good) / 1e3), of(&|o| o.1.years), mean(&|o| o.lost), mean(&|o| o.late), mean(&|o| o.closed)
        );
    }
}

struct Way {
    name: &'static str,
    /// The contracts it signs, the best first, and how many buildings it puts up at once.
    signs: &'static [Contract],
    at_once: usize,
    /// Leaves jobs to a helper when it has no time for them.
    helped: bool,
}

#[derive(Default)]
struct Life {
    /// Years until the player has enough for the old school.
    ready: Option<f64>,
    lost: usize,
    jobs: usize,
    /// In millions: cash at the end with everything sold, and what the jobs have brought, before tax.
    end: f64,
    made: f64,
}

/// A day of a careful player in the project on screen.
fn play(here: &mut Village) {
    let v = &mut here.venture;
    match v.stage {
        Stage::Planning | Stage::Refused => drop(v.submit()),
        Stage::Ready => {
            v.set_reserve(0.03).unwrap();
            let cash = v.balance(Account::Holding);
            for share in 55..75 {
                v.borrow_at_most(share as f64 / 100.0).unwrap();
                if v.still_to_pay() <= cash {
                    break;
                }
            }
            drop(v.close_loan());
        }
        Stage::Open => drop(v.refinance()),
        _ => {}
    }
    if v.trouble.is_some() && v.ask_for_time().is_err() {
        let _ = v.rescue();
    }
}

fn live_on(seed: u64, years: u32, w: &Way) -> Life {
    let (mut h, mut here) = Holding::begin(Site::corner_lot(), 900 + seed);
    let mut o = Life::default();
    let city = here.venture.site.city.clone();
    for day in 0..years * 365 {
        for number in 0..h.projects(&here).len() as u32 {
            h.go(&mut here, number);
            play(&mut here);
        }
        if o.ready.is_none() && h.offers(&here).pop().is_some_and(|site| h.can_start(&here, &site).is_ok()) {
            o.ready = Some(day as f64 / 365.0);
        }
        let building = h.jobs.running().filter(|j| j.opened.is_none()).count();
        if day % 30 == 0 && building < w.at_once {
            // The largest one that they are trusted with, and never the last of the cash for land.
            let spare = here.venture.balance(Account::Holding) / 2;
            let mut offers = h.job_offers(&here, &city);
            offers.sort_by_key(|o| -o.fee);
            let good = offers.iter().find_map(|o| w.signs.iter().find(|&&c| h.can_sign(&here, o, c).is_ok() && o.terms(h.jobs.rules, c).cash <= spare).map(|&c| (o, c)));
            if let Some((offer, contract)) = good {
                h.sign(&mut here, offer, contract).unwrap();
            }
        }
        if w.helped {
            for number in 0..h.jobs.all.len() as u32 {
                if h.care(&here) < 1.0 {
                    let _ = h.hand_to_helper(&mut here, number, true);
                }
            }
        }
        let late: Vec<u32> = h.jobs.running().filter(|j| j.opened.is_none() && j.ready(day) > j.promised && j.overtime(h.jobs.rules).is_some()).map(|j| j.number).collect();
        for number in late {
            let _ = h.hurry(&mut here, number);
        }
        h.step(&mut here);
        assert_eq!(h.imbalance(&here), 0);
    }
    for number in 0..h.projects(&here).len() as u32 {
        h.go(&mut here, number);
        let _ = here.sell();
    }
    for number in 0..h.jobs.all.len() as u32 {
        let _ = h.sell_job(&mut here, number);
    }
    h.step(&mut here);
    let all = h.projects(&here);
    o.end = dollars(here.venture.balance(Account::Holding) - all.iter().map(|v| v.venture.tax_due).sum::<i64>() - h.jobs.tax_due()) / 1e6;
    o.lost = all.iter().filter(|v| v.venture.stage == Stage::Lost).count();
    (o.jobs, o.made) = (h.jobs.all.len(), dollars(h.jobs.made()) / 1e6);
    o
}

fn main() {
    let arg = |k: usize, or: u64| std::env::args().nth(k).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (runs, years) = (arg(1, 48), arg(2, 15) as u32);
    println!("What companies ask for in ten years, middle [lowest and highest tenth]");
    for city in CITIES {
        market(city, (runs / 6).max(2));
    }
    println!("\n{runs} games of {years} years, from the corner lot with ${:.1}M", Site::corner_lot().player.cash / 1e6);
    use Contract::*;
    for w in [
        Way { name: "no jobs", signs: &[], at_once: 0, helped: false },
        Way { name: "one job at a time, looks after it", signs: &[Manage], at_once: 1, helped: true },
        Way { name: "one job at a time, shares the profit if it can", signs: &[Share, Manage], at_once: 1, helped: true },
        Way { name: "one job at a time, keeps the land if it can", signs: &[Land, Manage], at_once: 1, helped: true },
        Way { name: "every job there is, with help when short of time", signs: &[Share, Manage], at_once: 99, helped: true },
        Way { name: "every job there is, and does it all alone", signs: &[Share, Manage], at_once: 99, helped: false },
    ] {
        let all: Vec<Life> = (0..runs).into_par_iter().map(|s| live_on(s, years, &w)).collect();
        println!("{}", w.name);
        println!(
            "    ends with $M {};  jobs {}, which brought $M {};  enough for the school after {} years in {};  lost {} projects",
            mid(all.iter().map(|l| l.end).collect()), mid(all.iter().map(|l| l.jobs as f64).collect()), mid(all.iter().map(|l| l.made).collect()),
            mid(all.iter().filter_map(|l| l.ready).collect()), all.iter().filter(|l| l.ready.is_some()).count(), all.iter().map(|l| l.lost).sum::<usize>()
        );
    }
}
