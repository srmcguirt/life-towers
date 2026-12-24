//! The Deep Creek project: its books, its approvals, its neighbors and its place on the map.

use std::path::Path;

use life_towers::site::map::{Lot, SiteMap, inside, layout};
use life_towers::site::venture::{Account, Refusal, ShopDay, Trouble};
use life_towers::site::{Plan, Site, Stage, Venture, Village, usd};

fn site() -> &'static Site {
    Site::deep_creek()
}

fn kept() -> Plan {
    Plan { keep_school: true, ..Plan::default() }
}

/// Play a project to its opening, doing whatever the player has to do.
fn to_opening(v: &mut Venture) {
    for _ in 0..20 * 365 {
        match v.stage {
            Stage::Planning | Stage::Refused => drop(v.submit()),
            Stage::Ready => v.close_loan().unwrap(),
            Stage::Open => return,
            _ => {}
        }
        if v.trouble.is_some() {
            v.rescue().unwrap();
        }
        v.step(ShopDay::default());
        assert_eq!(v.imbalance(), 0, "day {}", v.day);
    }
    panic!("never opened: {:?}", v.stage);
}

#[test]
fn everything_stands_on_the_plot() {
    let map = SiteMap::load(Path::new("assets/sites/deep-creek")).unwrap();
    let lots = layout::SHOPS.iter().chain(&layout::ROWS).chain(&layout::PARKING).chain([&layout::PLAZA, &layout::SCHOOL, &layout::ANNEX]);
    let out: Vec<&Lot> = lots.filter(|l| !l.corners().iter().all(|&c| inside(c, &map.plot))).collect();
    assert!(out.is_empty(), "off the plot: {out:?}");
    assert_eq!(layout::ROWS.len() as u32 * site().townhomes.row, site().townhomes.most);
    assert!(map.buildings.len() > 1000 && map.trees.len() > 5000);
    assert_eq!(map.ground.height.len(), map.ground.cells * map.ground.cells);
}

#[test]
fn nothing_built_at_once_overlaps() {
    let built = [layout::SHOPS.as_slice(), &layout::ROWS, &layout::PARKING, &[layout::PLAZA]].concat();
    for (i, a) in built.iter().enumerate() {
        for b in &built[i + 1..] {
            for u in -10..=10 {
                for v in -10..=10 {
                    let p = a.point(a.long * u as f32 / 21.0, a.deep * v as f32 / 21.0);
                    assert!(!inside(p, &b.corners()), "{a:?} overlaps {b:?}");
                }
            }
        }
    }
}

#[test]
fn keeping_the_school_wins_the_neighbors_over() {
    let s = site();
    assert!(kept().welcome(s) > Plan::default().welcome(s) + 15.0);
    let odds = |p: Plan| {
        let mut v = Venture::new(s, 1);
        v.revise(p).unwrap();
        v.support = p.welcome(s);
        v.vote_odds()
    };
    assert!(odds(kept()) > odds(Plan::default()));
    assert!(odds(Plan { townhomes: 60, ..Plan::default() }) < odds(Plan::default()));
    // A good park, local shops and listening win back what clearing the school costs.
    let mut v = Venture::new(s, 1);
    let before = v.support;
    v.meet().unwrap();
    assert!(v.support > before);
}

#[test]
fn returns_come_years_after_the_money_goes_in() {
    for plan in [Plan::default(), kept()] {
        let o = Venture::new(site(), 3).outlook(plan);
        let (rent, paid, back) = (o.first_rent.unwrap(), o.first_payout.unwrap(), o.money_back.unwrap());
        assert!(rent > 3 * 365 && rent < paid && paid < back, "{rent} {paid} {back}");
        assert!(o.player_in > usd(1e6));
        // The deepest point comes well into the project, not on the first day.
        let low = o.months.iter().min_by_key(|m| m.player).unwrap();
        assert!(low.day > 2 * 365 && low.player < 0);
    }
}

#[test]
fn the_council_makes_a_refused_plan_wait() {
    let s = site();
    let greedy = Plan { townhomes: 60, buildings: 3, free_land: true, city_park: true, local_first: false, keep_school: false, flats: true };
    let refused = (0..40).find_map(|seed| {
        let mut v = Venture::new(s, seed);
        v.revise(greedy).unwrap();
        for _ in 0..8 * 365 {
            if v.stage == Stage::Planning {
                let _ = v.submit();
            }
            if v.stage == Stage::Refused {
                return Some(v);
            }
            v.step(ShopDay::default());
        }
        None
    });
    let mut v = refused.expect("a plan that ignores the council is sometimes refused");
    assert!(matches!(v.submit(), Err(Refusal::SamePlan { .. })));
    v.revise(kept()).unwrap();
    v.submit().unwrap();
    assert_eq!(v.stage, Stage::Rezoning);
}

#[test]
fn a_failed_project_costs_what_was_put_in_and_no_more() {
    let mut v = Venture::new(site(), 5);
    v.revise(kept()).unwrap();
    to_opening(&mut v);
    v.flats_let = 0.0;
    let holding = v.balance(Account::Holding);
    // Nobody ever rents a shop, and nobody buys a home.
    for _ in 0..6 * 365 {
        v.homes_sold = 0.0;
        v.step(ShopDay { bays: v.bays(), ..ShopDay::default() });
        assert_eq!(v.imbalance(), 0);
        if v.stage == Stage::Lost {
            break;
        }
    }
    assert_eq!(v.stage, Stage::Lost);
    assert!(v.loan.owed == 0 && v.balance(Account::Holding) >= 0 && v.balance(Account::Holding) <= holding);
    assert!(v.months.last().unwrap().player < 0);
}

#[test]
fn the_shops_fill_with_simulated_businesses_and_pay_rent() {
    let mut g = Village::new(site(), 7);
    g.venture.revise(kept()).unwrap();
    // Careful enough not to run out of money before the shops have filled.
    g.venture.borrow_at_most(0.55).unwrap();
    g.venture.set_reserve(0.03).unwrap();
    assert!(g.world.pop.len() > 10, "Deep Creek has shops before the village does");
    assert_eq!(g.world.portfolio().suites, 0);
    for _ in 0..20 * 365 {
        match g.venture.stage {
            Stage::Planning | Stage::Refused => drop(g.venture.submit()),
            Stage::Ready => g.venture.close_loan().unwrap(),
            _ => {}
        }
        if g.venture.trouble.is_some() {
            g.venture.ask_for_time().or_else(|_| g.venture.rescue()).unwrap();
        }
        g.step();
        assert_eq!(g.venture.imbalance(), 0);
        if g.venture.opened.is_some_and(|d| g.venture.day > d + 500) {
            break;
        }
    }
    let p = g.world.portfolio();
    assert_eq!(p.suites, g.venture.bays());
    assert!(p.let_suites * 10 > p.suites * 7, "{} of {} let", p.let_suites, p.suites);
    assert!(g.venture.first_rent.is_some());
    g.sell().unwrap();
    assert_eq!(g.venture.stage, Stage::Sold);
    assert_eq!(g.world.portfolio().suites, 0, "the shops belong to somebody else after a sale");
}

#[test]
fn the_same_seed_gives_the_same_story() {
    let run = || {
        let mut v = Venture::new(site(), 11);
        to_opening(&mut v);
        (v.day, v.balance(Account::Holding), v.news.len())
    };
    assert_eq!(run(), run());
}

/// A project that opens on a loan it cannot replace, in a slump, with nobody in the shops.
fn in_trouble(seed: u64, borrow: f64, aside: f64) -> Venture {
    let mut v = Venture::new(site(), seed);
    v.borrow_at_most(borrow).unwrap();
    v.set_reserve(aside).unwrap();
    to_opening(&mut v);
    v.swing = -1.0;
    for _ in 0..4 * 365 {
        if v.trouble.is_some() || v.stage != Stage::Open {
            break;
        }
        (v.homes_sold, v.flats_let) = (0.0, 0.0);
        v.step(ShopDay { bays: v.bays(), ..ShopDay::default() });
        assert_eq!(v.imbalance(), 0);
    }
    v
}

#[test]
fn a_slump_sinks_projects_that_borrowed_all_they_could() {
    for plan in [Plan::default(), kept()] {
        let mut v = Venture::new(site(), 1);
        v.support = plan.welcome(site());
        let bold = v.slump_odds(plan);
        v.borrow_at_most(0.55).unwrap();
        v.set_reserve(0.03).unwrap();
        let careful = v.slump_odds(plan);
        assert!((8..=40).contains(&bold.lost), "{bold:?}");
        assert!(careful.lost <= 4 && careful.bad > bold.bad, "{careful:?}");
    }
}

#[test]
fn unpaid_bills_start_a_clock_and_the_bank_keeps_to_it() {
    let mut v = in_trouble(5, 1.0, 0.0);
    let t = v.trouble.expect("nobody rents and nothing is promised any more");
    let holding = v.balance(Account::Holding);
    while v.stage == Stage::Open {
        assert!(v.day <= t.until, "the bank waits no longer than it said");
        v.step(ShopDay { bays: v.bays(), ..ShopDay::default() });
        assert_eq!(v.imbalance(), 0);
    }
    assert_eq!(v.stage, Stage::Lost);
    assert_eq!((v.loan.owed, v.behind()), (0, 0));
    // The bank cannot reach the player's other money.
    assert!(v.balance(Account::Holding) >= holding - v.tax_due && v.balance(Account::Holding) > 0);
}

#[test]
fn the_player_can_buy_time_and_put_in_more() {
    let mut v = in_trouble(5, 1.0, 0.0);
    let (mine, theirs) = v.rescue_cost();
    assert!(mine > 0);
    if v.bank_would_wait() {
        let owed = v.loan.owed;
        v.ask_for_time().unwrap();
        assert!(v.loan.owed > owed, "late interest is added to the loan");
        assert_eq!(v.ask_for_time(), Err(if v.trouble.is_some() { Refusal::Already } else { Refusal::NotNow }));
    } else {
        assert!(matches!(v.ask_for_time(), Err(Refusal::BankSaysNo { .. })));
    }
    let mut v = in_trouble(5, 1.0, 0.0);
    let (before, paid, earlier) = (v.balance(Account::Holding), v.you.paid_in, v.rescued);
    if before >= mine {
        v.rescue().unwrap();
        assert_eq!((before - v.balance(Account::Holding), v.you.paid_in - paid), (mine, mine));
        assert!(v.trouble.is_none() && v.behind() == 0 && v.rescued == earlier + mine);
    } else {
        assert!(matches!(v.rescue(), Err(Refusal::Short { .. })));
    }
    assert!(theirs == 0 || theirs <= mine + 1);
    assert_eq!(v.imbalance(), 0);
}

#[test]
fn money_put_aside_lasts_longer() {
    let days = |aside| {
        let v = in_trouble(5, 0.6, aside);
        v.day - v.opened.unwrap()
    };
    assert!(days(0.05) > days(0.0) + 60);
}

#[test]
fn tenants_who_signed_early_move_in() {
    let mut g = Village::new(site(), 500);
    for _ in 0..12 * 365 {
        match g.venture.stage {
            Stage::Planning | Stage::Refused => drop(g.venture.submit()),
            Stage::Ready => g.venture.close_loan().unwrap(),
            _ => {}
        }
        if g.venture.trouble.is_some() {
            g.venture.ask_for_time().or_else(|_| g.venture.rescue()).unwrap();
        }
        g.step();
        if g.venture.opened.is_some_and(|d| g.venture.day == d + 5) {
            break;
        }
    }
    let share = g.venture.shops.let_bays as f64 / g.venture.shops.bays as f64;
    assert!(g.venture.prelet > 0.2 && share > 0.8 * g.venture.prelet, "{share} let, {} signed", g.venture.prelet);
}

/// A day on which every shop is let at the rent the village was planned with.
fn full(v: &Venture) -> ShopDay {
    let rent = usd(v.bays() as f64 * site().shops.bay * site().shops.rent / 365.0);
    ShopDay { net: rent, rent, let_bays: v.bays(), bays: v.bays() }
}

#[test]
fn shop_rents_keep_up_with_other_prices() {
    let mut g = Village::new(site(), 7);
    let (rent, home) = (g.to_dollars(1_000_000), g.venture.home_price());
    g.venture.day = 10 * 365;
    let (later, home_later) = (g.to_dollars(1_000_000), g.venture.home_price());
    assert!((later as f64 / rent as f64 - home_later / home).abs() < 1e-6, "{rent} became {later}");
    assert!(later > rent * 6 / 5);
}

#[test]
fn giving_up_hands_over_the_shops() {
    let mut g = Village::new(site(), 7);
    for _ in 0..20 * 365 {
        match g.venture.stage {
            Stage::Planning | Stage::Refused => drop(g.venture.submit()),
            Stage::Ready => g.venture.close_loan().unwrap(),
            _ => {}
        }
        if g.venture.trouble.is_some() {
            g.venture.ask_for_time().or_else(|_| g.venture.rescue()).unwrap();
        }
        g.step();
        if g.venture.opened.is_some_and(|d| g.venture.day > d + 30) {
            break;
        }
    }
    assert!(g.give_up().is_err(), "only a project in trouble can be given up");
    g.venture.trouble = Some(Trouble { since: g.venture.day, until: g.venture.day + 90, loan_due: true });
    assert!(g.world.portfolio().suites > 0);
    g.give_up().unwrap();
    assert_eq!((g.venture.stage, g.world.portfolio().suites), (Stage::Lost, 0));
}

#[test]
fn a_bank_that_has_been_paid_back_cannot_take_the_village() {
    let mut v = Venture::new(site(), 5);
    // Enough homes to pay off the whole loan.
    v.revise(Plan { buildings: 1, flats: false, townhomes: 36, ..Plan::default() }).unwrap();
    v.borrow_at_most(0.45).unwrap();
    v.set_reserve(0.03).unwrap();
    to_opening(&mut v);
    assert!(v.reserve > 0 && v.loan.owed > 0);
    let mut warned = false;
    for _ in 0..8 * 365 {
        if v.loan.owed == 0 {
            break;
        }
        // The loan falls due just before the last homes pay it off.
        if !warned && v.loan.owed < usd(v.home_price()) {
            v.trouble = Some(Trouble { since: v.day, until: v.day + 90, loan_due: true });
            warned = true;
        }
        let day = full(&v);
        v.step(day);
    }
    assert!(warned && v.loan.owed == 0, "owes {}", v.loan.owed);
    for _ in 0..120 {
        let day = full(&v);
        v.step(day);
        assert_eq!(v.imbalance(), 0);
    }
    assert_eq!((v.stage, v.trouble), (Stage::Open, None));
    assert_eq!(v.reserve, 0, "what was put aside for the loan is free again");
}

#[test]
fn shops_that_cost_more_than_they_earn_run_up_bills() {
    let mut v = Venture::new(site(), 5);
    to_opening(&mut v);
    let mut late = false;
    for _ in 0..2 * 365 {
        if v.stage != Stage::Open {
            break;
        }
        (v.homes_sold, v.flats_let) = (0.0, 0.0);
        v.step(ShopDay { net: -usd(2000.0), bays: v.bays(), ..ShopDay::default() });
        assert!(v.balance(Account::Project) >= v.reserve && v.reserve >= 0, "{} on day {}", v.balance(Account::Project), v.day);
        assert_eq!(v.imbalance(), 0);
        late |= v.behind() > 0;
    }
    assert!(late);
}
