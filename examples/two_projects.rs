//! Is a second project worth it? Deep Creek alone, and with the corner lot bought once Deep Creek is
//! being built, for a player who borrows all they can and one who is careful.
//!
//!   cargo run --release --example two_projects -- [runs]

use life_towers::site::{Account, Holding, Site, Stage, Village, dollars};
use rayon::prelude::*;

const YEARS: u32 = 16;

struct Life {
    /// What each project has made the player, in millions.
    gains: Vec<f64>,
    lost: Vec<bool>,
    /// The least cash there ever was in the holding company.
    low: f64,
}

fn play(here: &mut Village, careful: bool) {
    let v = &mut here.venture;
    match v.stage {
        Stage::Planning | Stage::Refused => drop(v.submit()),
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
}

fn live(seed: u64, second: bool, careful: bool) -> Life {
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), 500 + seed);
    let mut low = f64::MAX;
    for _ in 0..YEARS * 365 {
        let count = h.projects(&here).len() as u32;
        for number in 0..count {
            h.go(&mut here, number);
            play(&mut here, careful);
        }
        h.go(&mut here, 0);
        if second && count == 1 && here.venture.stage >= Stage::Building {
            let site = h.offers(&here).remove(0);
            h.start(&mut here, site).unwrap();
        }
        h.step(&mut here);
        assert_eq!(h.imbalance(&here), 0);
        low = low.min(dollars(here.venture.balance(Account::Holding)) / 1e6);
    }
    for number in 0..h.projects(&here).len() as u32 {
        h.go(&mut here, number);
        let _ = here.sell();
    }
    // The tax on the sales falls due.
    h.step(&mut here);
    let all = h.projects(&here);
    // What a project has made is all it ever sent the player, less all it was given.
    let gains = all.iter().map(|v| dollars(v.venture.balance(Account::Holding) + v.venture.balance(Account::Outside) - v.venture.tax_due) / 1e6).collect();
    Life { gains, lost: all.iter().map(|v| v.venture.stage == Stage::Lost).collect(), low }
}

fn main() {
    let runs: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(96);
    for careful in [false, true] {
        for second in [false, true] {
            let all: Vec<Life> = (0..runs).into_par_iter().map(|s| live(s, second, careful)).collect();
            let mid = |pick: &dyn Fn(&Life) -> Option<f64>| {
                let mut x: Vec<f64> = all.iter().filter_map(pick).collect();
                x.sort_by(f64::total_cmp);
                if x.is_empty() { "-".to_owned() } else { format!("{:+.2} [{:+.2} {:+.2}]", x[x.len() / 2], x[x.len() / 10], x[x.len() * 9 / 10]) }
            };
            let lost = |k: usize| all.iter().filter(|l| l.lost.get(k) == Some(&true)).count();
            println!(
                "{} {}  you gain ${}M  (Deep Creek {}, corner {})  lost: Deep Creek {}, corner {} of {runs}  least cash ${}M",
                if careful { "careful     " } else { "borrows most" }, if second { "two projects" } else { "one project " },
                mid(&|l| Some(l.gains.iter().sum())), mid(&|l| Some(l.gains[0])), mid(&|l| l.gains.get(1).copied()), lost(0), lost(1), mid(&|l| Some(l.low))
            );
        }
    }
}
