//! Starting small: from the corner lot with a small bank account to the old Deep Creek school. How many
//! get there, how long it takes, and how many lose something on the way.
//!
//!   cargo run --release --example climb -- [runs] [years]

use life_towers::site::{Account, Deal, Holding, Site, Stage, Village, Who, dollars};
use rayon::prelude::*;

#[derive(Default)]
struct Life {
    /// Years until the school site is started and until it opens.
    began: Option<f64>,
    opened: Option<f64>,
    lost: usize,
    projects: usize,
    /// In millions: cash at the end, with every place sold.
    end: f64,
    /// The part of the owners' money that the school's investors asked for.
    asked: f64,
}

struct Way {
    name: &'static str,
    careful: bool,
    promises: bool,
}

/// A day of somebody who does the obvious thing in the project on screen.
fn play(here: &mut Village, w: &Way) {
    let v = &mut here.venture;
    match v.stage {
        Stage::Planning | Stage::Refused => drop(v.submit()),
        Stage::Ready => {
            if w.careful {
                // As little as the player's own cash allows.
                v.set_reserve(0.03).unwrap();
                let cash = v.balance(Account::Holding);
                for share in 55..75 {
                    v.borrow_at_most(share as f64 / 100.0).unwrap();
                    if v.still_to_pay() <= cash {
                        break;
                    }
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
    if !w.promises || v.stage < Stage::Design {
        return;
    }
    let empty = v.shops.bays - v.shops.let_bays;
    for who in Who::ALL {
        // Only promise to fill shops while there are enough empty ones.
        if v.stage != Stage::Open || !matches!(who, Who::Center | Who::Lender) || empty >= 2 * v.wanted(who) {
            drop(v.make_promise(who));
        }
    }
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

fn live(seed: u64, years: u32, w: &Way) -> Life {
    let (mut h, mut here) = Holding::begin(Site::corner_lot(), 900 + seed);
    let mut o = Life::default();
    for day in 0..years * 365 {
        for number in 0..h.projects(&here).len() as u32 {
            h.go(&mut here, number);
            play(&mut here, w);
        }
        let year = day as f64 / 365.0;
        // The old school as soon as the player has their part.
        if let Some(site) = h.offers(&here).pop() {
            let asked = h.asks(&here, &site);
            if h.start(&mut here, site).is_ok() {
                (o.began, o.asked) = (Some(year), asked);
            }
        } else if o.opened.is_none() {
            o.opened = h.projects(&here)[1].venture.opened.map(|_| year);
        }
        h.step(&mut here);
        assert_eq!(h.imbalance(&here), 0);
    }
    for number in 0..h.projects(&here).len() as u32 {
        h.go(&mut here, number);
        let _ = here.sell();
    }
    h.step(&mut here);
    let all = h.projects(&here);
    o.end = dollars(here.venture.balance(Account::Holding) - all.iter().map(|v| v.venture.tax_due).sum::<i64>()) / 1e6;
    (o.lost, o.projects) = (all.iter().filter(|v| v.venture.stage == Stage::Lost).count(), all.len());
    o
}

fn main() {
    let arg = |k: usize, or: u64| std::env::args().nth(k).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (runs, years) = (arg(1, 96), arg(2, 20) as u32);
    println!("{runs} games of {years} years, from the corner lot with ${:.1}M", Site::corner_lot().player.cash / 1e6);
    for w in [
        Way { name: "careful, keeps promises", careful: true, promises: true },
        Way { name: "careful, promises nothing", careful: true, promises: false },
        Way { name: "borrows most, keeps promises", careful: false, promises: true },
    ] {
        let all: Vec<Life> = (0..runs).into_par_iter().map(|s| live(s, years, &w)).collect();
        let mid = |pick: &dyn Fn(&Life) -> Option<f64>| {
            let mut x: Vec<f64> = all.iter().filter_map(pick).collect();
            x.sort_by(f64::total_cmp);
            if x.is_empty() { "never".to_owned() } else { format!("{:.1} [{:.1} {:.1}] in {}", x[x.len() / 2], x[x.len() / 10], x[x.len() * 9 / 10], x.len()) }
        };
        println!("{}", w.name);
        println!("    years to start the school {}, to open it {}", mid(&|l| l.began), mid(&|l| l.opened));
        println!("    investors asked for {} percent;  lost {} projects in {} games;  ends with $M {}", mid(&|l| l.began.map(|_| 100.0 * l.asked)), all.iter().map(|l| l.lost).sum::<usize>(), all.iter().filter(|l| l.lost > 0).count(), mid(&|l| Some(l.end)));
    }
}
