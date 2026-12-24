//! Are local partners worth it? Deep Creek for a careful player who promises nothing, one who keeps
//! every promise they can, and one who promises everything and then does nothing about it.
//!
//!   cargo run --release --example partners -- [runs]

use life_towers::site::{Account, Deal, Holding, Site, Stage, Venture, Who, dollars};
use rayon::prelude::*;

const YEARS: u32 = 16;

#[derive(Default)]
struct Life {
    gain: f64,
    lost: bool,
    /// Shops let and jobs, on an average day from the second year on.
    full: f64,
    days: f64,
    /// Promises kept and broken.
    kept: [u32; 5],
    broken: [u32; 5],
    /// Owners from the partners: how many came, and how many lasted a year or did not.
    came: u32,
    lasted: u32,
    closed: u32,
    /// Every new business in the project's shops after opening day: how many had a full year to show, and how many lasted it.
    new: u32,
    grew: u32,
}

fn live(seed: u64, kind: usize) -> Life {
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), 500 + seed);
    let mut o = Life::default();
    // Businesses less than a year old, with the day each came.
    let mut young: Vec<(u64, u32)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for day in 0..YEARS * 365 {
        let v = &mut here.venture;
        match v.stage {
            Stage::Planning | Stage::Refused => drop(v.submit()),
            Stage::Ready => {
                v.borrow_at_most(0.55).unwrap();
                v.set_reserve(0.03).unwrap();
                drop(v.close_loan());
            }
            Stage::Open => drop(v.refinance()),
            _ => {}
        }
        if v.trouble.is_some() && v.ask_for_time().is_err() {
            let _ = v.rescue();
        }
        // The first round of promises in the middle of the design work, and no more in the last years.
        if kind > 0 && v.stage >= Stage::Design && day < (YEARS - 4) * 365 {
            let empty = v.shops.bays - v.shops.let_bays;
            for who in Who::ALL {
                // Only promise to fill shops while there are enough empty ones.
                let tight = kind == 1 && v.stage == Stage::Open && matches!(who, Who::Center | Who::Lender) && empty < 2 * v.wanted(who);
                if !tight {
                    drop(v.make_promise(who));
                }
            }
        }
        if kind == 1 {
            let todo = |v: &Venture, w: Who| v.promise(w).is_some_and(|p| p.due.is_some() && p.done < p.need);
            if todo(&here.venture, Who::Street) {
                drop(here.venture.hold_market());
            }
            if todo(&here.venture, Who::College) {
                drop(here.hold_classes());
            }
            let (starter, lend) = (todo(&here.venture, Who::Center), todo(&here.venture, Who::Lender));
            if let Some(owners) = here.owners.clone() {
                let (deal, loan) = if starter { (Deal::Starter, false) } else { (Deal::Usual, lend) };
                let odds = |a| here.world.prospects(&here.with_deal(a, deal, loan));
                let best = owners.people.iter().max_by(|a, b| odds(a).total_cmp(&odds(b))).unwrap().uid;
                o.came += here.take_in(best, deal, loan).is_ok() as u32;
            }
        }
        let told = here.venture.news.len();
        h.step(&mut here);
        assert_eq!(h.imbalance(&here), 0);
        assert_eq!(here.world.ledger.imbalance(here.world.firm_cash_total()), 0);
        for (_, text) in &here.venture.news[told..] {
            for (k, who) in Who::ALL.iter().enumerate() {
                let name = who.name(&here.venture.site.partners);
                o.kept[k] += text.starts_with(&format!("You kept your promise to {name}")) as u32;
                o.broken[k] += text.starts_with(&format!("You broke your promise to {name}")) as u32;
            }
            o.lasted += text.contains("has made it through its first year") as u32;
            o.closed += text.contains("did not make it through its first year") as u32;
        }
        let w = &here.world;
        for i in (0..w.pop.len()).filter(|&i| w.is_mine(w.pop.suite_idx[i] as usize)) {
            if seen.insert(w.pop.uid[i]) {
                young.push((w.pop.uid[i], day));
            }
        }
        young.retain(|&(uid, came)| {
            let (gone, old) = (w.firm_by_uid(uid).is_none(), day >= came + 365);
            (o.new, o.grew) = (o.new + (gone || old) as u32, o.grew + (old && !gone) as u32);
            !gone && !old
        });
        let v = &here.venture;
        if v.stage == Stage::Open && v.opened.is_some_and(|d| v.day > d + 365) {
            o.full += v.shops.let_bays as f64 / v.shops.bays as f64;
            o.days += 1.0;
        }
    }
    let _ = here.sell();
    h.step(&mut here);
    let v = &here.venture;
    o.gain = dollars(v.balance(Account::Holding) + v.balance(Account::Outside) - v.tax_due) / 1e6;
    o.lost = v.stage == Stage::Lost;
    o
}

fn main() {
    let runs: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(96);
    for (kind, name) in ["promises nothing", "keeps promises  ", "breaks promises "].into_iter().enumerate() {
        let all: Vec<Life> = (0..runs).into_par_iter().map(|s| live(s, kind)).collect();
        let mut gain: Vec<f64> = all.iter().map(|l| l.gain).collect();
        gain.sort_by(f64::total_cmp);
        let sum = |pick: &dyn Fn(&Life) -> f64| all.iter().map(pick).sum::<f64>();
        println!(
            "{name}  you gain ${:+.2}M [{:+.2} {:+.2}]  lost {} of {runs}  shops let {:.1}%  tenants that last a year {:.1}%",
            gain[gain.len() / 2], gain[gain.len() / 10], gain[gain.len() * 9 / 10], all.iter().filter(|l| l.lost).count(), 100.0 * sum(&|l| l.full) / sum(&|l| l.days), 100.0 * sum(&|l| l.grew as f64) / sum(&|l| l.new as f64)
        );
        if kind > 0 {
            let tally = |pick: &dyn Fn(&Life) -> [u32; 5]| (0..5).map(|k| all.iter().map(|l| pick(l)[k]).sum::<u32>().to_string()).collect::<Vec<_>>().join(" ");
            println!("    promises (office center lender street college): kept {}, broken {};  owners taken in {}, lasted a year {}, closed {}", tally(&|l| l.kept), tally(&|l| l.broken), sum(&|l| l.came as f64), sum(&|l| l.lasted as f64), sum(&|l| l.closed as f64));
        }
    }
}
