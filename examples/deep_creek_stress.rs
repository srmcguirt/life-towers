//! What recessions do to the Deep Creek project, for four kinds of player: one who never reacts, one who
//! reacts but prepared nothing, one who borrowed less and put money aside, and one who does that and
//! goes on building after opening day.
//!
//!   cargo run --release --example deep_creek_stress -- [runs]

use life_towers::Phase;
use life_towers::site::{Account, Holding, Plan, Site, Stage, dollars};
use rayon::prelude::*;

#[derive(Default)]
struct Life {
    lost: bool,
    stuck: bool,
    troubled: bool,
    rescued: f64,
    gain: f64,
    /// Worst swing from a year before opening to three years after.
    slump: f64,
    opened: bool,
    /// Times something was built after opening day.
    added: u32,
    let_by: [(f64, f64); 4],
    low: f64,
    holding: f64,
    why: String,
}

fn live(seed: u64, keep_school: bool, kind: usize) -> Life {
    let site = Site::deep_creek();
    let (mut h, mut g) = Holding::begin(site, 500 + seed);
    g.venture.revise(Plan { keep_school, ..Plan::default() }).unwrap();
    let careful = kind >= 2;
    let mut o = Life { low: 1.0, ..Life::default() };
    let mut swings = Vec::new();
    for _ in 0..30 * 365 {
        let v = &mut g.venture;
        match v.stage {
            Stage::Planning | Stage::Refused => drop(v.submit()),
            Stage::Ready => {
                if careful {
                    v.set_reserve(0.03).unwrap();
                    v.borrow_at_most(0.55).unwrap();
                }
                drop(v.close_loan());
            }
            Stage::Open => {
                drop(v.refinance());
                if careful {
                    v.cut_home_price(if v.swing < -0.3 { 0.1 } else { 0.0 });
                }
                let next = if v.plan.buildings < v.plan.most_buildings(site) { v.plan.with_building(false) } else { v.plan.with_row(site) };
                if kind == 3 && v.can_add(next).is_ok() && v.balance(Account::Holding) > 2 * v.quote(next).you {
                    v.add(next).unwrap();
                    o.added += 1;
                }
            }
            Stage::Sold | Stage::Lost => break,
            _ => {}
        }
        if v.trouble.is_some() {
            o.troubled = true;
            if kind > 0 && v.ask_for_time().is_err() {
                let _ = v.rescue();
            }
        }
        if v.opened.is_some_and(|d| v.day >= d + 3650) && v.sale_proceeds() >= 0 {
            g.sell().unwrap();
            continue;
        }
        h.step(&mut g);
        assert_eq!(g.venture.imbalance(), 0);
        swings.push(g.venture.swing);
        if g.venture.opened.is_some_and(|d| g.venture.day > d + 730) && g.venture.stage == Stage::Open {
            let k = match g.world.cycle.phase { Phase::Recession => 0, Phase::Recovery => 1, Phase::Normal => 2, Phase::Boom => 3 };
            let share = g.venture.shops.let_bays as f64 / g.venture.shops.bays as f64;
            o.let_by[k].0 += share;
            o.let_by[k].1 += 1.0;
            o.low = o.low.min(share);
        }
    }
    let v = &g.venture;
    if let Some(d) = v.opened {
        let near = &swings[(d as usize - 365).min(swings.len())..(d as usize + 1095).min(swings.len())];
        o.slump = near.iter().fold(9.0, |a, &b| f64::min(a, b));
        o.opened = true;
    }
    o.lost = v.stage == Stage::Lost;
    o.stuck = v.stage < Stage::Sold;
    o.rescued = dollars(v.rescued) / 1e6;
    o.gain = dollars(v.months.last().unwrap().player) / 1e6;
    o.holding = dollars(v.balance(Account::Holding)) / 1e6;
    if o.lost {
        o.why = v.news.iter().rev().take(9).rev().map(|n| format!("   {} {}", v.date_on(n.0), n.1)).collect::<Vec<_>>().join("\n");
    }
    o
}

fn main() {
    let runs: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(40);
    let show = std::env::args().nth(2).is_some();
    for keep in [false, true] {
        for kind in 0..4 {
            let all: Vec<Life> = (0..runs).into_par_iter().map(|s| live(s, keep, kind)).collect();
            let lost = |f: &dyn Fn(&Life) -> bool| {
                let some: Vec<&Life> = all.iter().filter(|l| f(l)).collect();
                format!("{}/{}", some.iter().filter(|l| l.lost).count(), some.len())
            };
            let mut gain: Vec<f64> = all.iter().map(|l| l.gain).collect();
            gain.sort_by(f64::total_cmp);
            let at = |q: f64| gain[(q * (gain.len() - 1) as f64) as usize];
            println!(
                "{} {:8}  lost {}  (deep slump near opening {}, mild {}, none {})  in trouble {}  rescued {} (avg ${:.2}M)  stuck {}  added {}  gain {:+.2} [{:+.2} {:+.2} {:+.2} {:+.2}]",
                if keep { "keep school" } else { "build new  " }, ["passive", "ordinary", "careful", "builder"][kind], lost(&|_| true),
                lost(&|l| l.opened && l.slump < -0.7), lost(&|l| l.opened && l.slump < -0.3 && l.slump >= -0.7), lost(&|l| l.opened && l.slump >= -0.3),
                all.iter().filter(|l| l.troubled).count(), all.iter().filter(|l| l.rescued > 0.0).count(),
                all.iter().map(|l| l.rescued).sum::<f64>() / all.iter().filter(|l| l.rescued > 0.0).count().max(1) as f64,
                all.iter().filter(|l| l.stuck).count(), all.iter().map(|l| l.added).sum::<u32>(), at(0.5), at(0.0), at(0.1), at(0.9), at(1.0)
            );
            let deep = |a: f64, b: f64| lost(&|l| l.opened && l.slump < a && l.slump >= b);
            println!("    lost by depth of slump near opening: -0.7 to -1 {}, -1 to -1.3 {}, deeper {}; never opened {}", deep(-0.7, -1.0), deep(-1.0, -1.3), deep(-1.3, -9.0), lost(&|l| !l.opened));
            let share = |k: usize| 100.0 * all.iter().map(|l| l.let_by[k].0).sum::<f64>() / all.iter().map(|l| l.let_by[k].1).sum::<f64>().max(1.0);
            let mut low: Vec<f64> = all.iter().map(|l| 100.0 * l.low).collect();
            low.sort_by(f64::total_cmp);
            println!("    shops let: recession {:.0}%, recovery {:.0}%, normal {:.0}%, boom {:.0}%; lowest in a run {:.0}% (worst {:.0}%)", share(0), share(1), share(2), share(3), low[low.len() / 2], low[0]);
            if show {
                all.iter().filter(|l| l.lost).take(4).for_each(|l| println!("  slump {:.2}, cash left {:.2}M\n{}", l.slump, l.holding, l.why));
            }
        }
    }
}
