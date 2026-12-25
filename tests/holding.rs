//! Several projects under one holding company: one bank account, one economy, separate loans.

use life_towers::site::layout::{EMPTY_LOT, along};
use life_towers::site::map::inside;
use life_towers::site::venture::Account;
use life_towers::site::{Holding, Plan, Site, Stage, Village, usd};

/// Press the obvious button in the project on screen.
fn play(here: &mut Village) {
    let v = &mut here.venture;
    match v.stage {
        Stage::Planning | Stage::Refused => drop(v.submit()),
        Stage::Ready => drop(v.close_loan()),
        Stage::Open => drop(v.refinance()),
        _ => {}
    }
    if v.trouble.is_some() && v.ask_for_time().is_err() {
        let _ = v.rescue();
    }
}

/// Go round every project and see to it, then come back.
fn round(h: &mut Holding, here: &mut Village) {
    let back = here.number;
    for number in 0..h.projects(here).len() as u32 {
        h.go(here, number);
        play(here);
    }
    h.go(here, back);
}

fn corner(h: &Holding, here: &Village) -> Site {
    h.offers(here).into_iter().find(|s| s.id == "corner-lot").expect("the corner lot is for sale")
}

/// Deep Creek, with the corner lot bought after two and a half years.
fn two(seed: u64) -> (Holding, Village) {
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), seed);
    for _ in 0..900 {
        round(&mut h, &mut here);
        h.step(&mut here);
    }
    let site = corner(&h, &here);
    h.start(&mut here, site).unwrap();
    (h, here)
}

#[test]
fn money_balances_across_projects_every_day() {
    let (mut h, mut here) = two(3);
    let mut opened = 0;
    for day in 0..12 * 365u32 {
        round(&mut h, &mut here);
        h.step(&mut here);
        assert_eq!(h.imbalance(&here), 0, "day {day}");
        let all = h.projects(&here);
        assert!(all.iter().all(|v| v.number == here.number || v.venture.balance(Account::Holding) == 0), "one bank account");
        assert!(all.iter().all(|v| v.world.tick == all[0].world.tick && v.world.cycle.mood == all[0].world.cycle.mood), "one calendar and one economy");
        assert!(all.iter().all(|v| v.venture.date() == all[0].venture.date()));
        opened = all.iter().filter(|v| v.venture.opened.is_some()).count();
    }
    assert_eq!(opened, 2);
}

#[test]
fn looking_at_another_project_changes_nothing() {
    let run = |peek: bool| {
        let (mut h, mut here) = two(7);
        for day in 0..6 * 365u32 {
            round(&mut h, &mut here);
            if peek && day % 11 == 0 {
                h.go(&mut here, day / 11 % 2);
            }
            h.step(&mut here);
        }
        let cash = here.venture.balance(Account::Holding);
        (cash, h.projects(&here).iter().map(|v| (v.venture.day, v.venture.loan.owed, v.venture.you.received, v.venture.news.len())).collect::<Vec<_>>())
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn a_bank_that_takes_one_project_cannot_reach_the_other() {
    let (mut h, mut here) = two(3);
    for _ in 0..8 * 365 {
        if h.projects(&here).iter().all(|v| v.venture.stage == Stage::Open) {
            break;
        }
        round(&mut h, &mut here);
        h.step(&mut here);
    }
    h.go(&mut here, 1);
    assert_eq!((here.venture.site.id.as_str(), here.venture.stage), ("corner-lot", Stage::Open));
    let (cash, other) = (here.venture.balance(Account::Holding), (h.projects(&here)[0].venture.loan.owed, h.projects(&here)[0].venture.value()));
    // Nobody pays rent any more, and the player does nothing about it.
    here.venture.trouble = Some(life_towers::site::venture::Trouble { since: here.venture.day, until: here.venture.day, loan_due: true });
    here.give_up().unwrap();
    assert_eq!(here.venture.stage, Stage::Lost);
    assert!(here.venture.balance(Account::Holding) >= cash, "the holding company loses nothing more");
    let first = h.projects(&here)[0];
    assert_eq!(((first.venture.loan.owed, first.venture.value()), first.venture.stage), (other, Stage::Open));
    assert_eq!(h.imbalance(&here), 0);
}

#[test]
fn a_project_answers_only_for_its_own_gains() {
    let (mut h, mut here) = two(5);
    // Nothing has been spent on the corner lot, so it has made and cost nothing.
    assert_eq!(here.venture.months.last().unwrap().player, 0);
    assert!(here.venture.balance(Account::Holding) > 0, "the bank account came along");
    here.venture.submit().unwrap();
    for _ in 0..30 {
        h.step(&mut here);
    }
    assert_eq!(here.venture.months.last().unwrap().player, -usd(here.venture.site.pursuit.bid) - if here.venture.stage > Stage::Selection { usd(here.venture.site.pursuit.diligence) } else { 0 });
}

#[test]
fn a_later_project_starts_at_the_prices_of_its_day() {
    let (h, mut here) = Holding::begin(Site::deep_creek(), 1);
    let now = corner(&h, &here);
    assert_eq!(now.land.price, Site::corner_lot().land.price);
    let mut h = h;
    for _ in 0..10 * 365 {
        h.step(&mut here);
    }
    let later = corner(&h, &here);
    let up = 1.025f64.powi(10);
    for (a, b) in [(later.land.price, now.land.price), (later.shops.cost, now.shops.cost), (later.shops.rent, now.shops.rent), (later.economy.credit, now.economy.credit)] {
        assert!((a / b - up).abs() < 1e-9);
    }
    // Everything is dearer, so nothing is a better or a worse deal, and work takes as long.
    let plan = Plan::default().sensible(&later);
    let (then, today) = (plan.budget(&later), plan.budget(&now));
    assert!((then.total() as f64 / today.total() as f64 - up).abs() < 1e-3);
    assert_eq!(plan.build_months(&later, then.building()), plan.build_months(&now, today.building()));
    h.start(&mut here, later).unwrap();
    assert!(h.offers(&here).is_empty(), "one project to a plot");
    assert_eq!(here.venture.date(), h.projects(&here)[0].venture.date());
}

/// The same rules as for the school site: it fits, it is joined to the highway, and people can walk there.
#[test]
fn the_corner_lot_could_be_built() {
    let s = Site::corner_lot();
    let plan = Plan { keep_school: true, flats: true, townhomes: 30, buildings: 3, free_land: true, city_park: true, local_first: true, odd: 0 }.sensible(s);
    assert_eq!(plan, Plan { keep_school: false, flats: false, townhomes: 0, buildings: 1, free_land: false, city_park: false, local_first: true, odd: 0 });
    let l = plan.layout(s);
    assert!(l.stalls.len() as f64 >= plan.stalls(s), "{} spaces of {}", l.stalls.len(), plan.stalls(s));
    let lots: Vec<_> = l.shops.iter().chain(&l.stalls).chain([&l.plaza]).collect();
    for (i, a) in lots.iter().enumerate() {
        assert!(a.corners().iter().all(|&c| inside(c, &EMPTY_LOT)), "{a:?} is off the lot");
        for b in &lots[i + 1..] {
            for u in -4..=4 {
                for v in -4..=4 {
                    assert!(!inside(a.point(a.long * u as f32 / 8.2, a.deep * v as f32 / 8.2), &b.corners()), "{a:?} overlaps {b:?}");
                }
            }
        }
        // Clear of the road, but every parking space opens onto it.
        assert!(a.corners().iter().all(|&c| l.to_road(c) > -0.05), "{a:?} stands on the road");
    }
    assert!(l.stalls.iter().all(|a| a.corners().iter().any(|&c| l.to_road(c) < 0.1)));
    let door = l.shops[0].point(0.0, l.shops[0].deep / 2.0);
    let other = l.shops[0].point(0.0, -l.shops[0].deep / 2.0);
    assert!(l.to_walk(door).min(l.to_walk(other)) < 0.6, "a sidewalk runs along the shops");
    // The second road starts on the first, and the walks join.
    assert!(along(l.roads[1].line[0], &l.roads[0].line) < 0.1 && along(l.walks[1][0], &l.walks[0]) < 0.1);
    let used: f32 = l.shops.iter().chain(&l.stalls).map(|a| a.long * a.deep).sum::<f32>();
    assert!(used < 2430.0);
}
