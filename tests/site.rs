//! The Deep Creek project: its books, its approvals, its neighbors and its place on the map.

use std::path::Path;

use life_towers::site::layout::{EMPTY_LOT, POND, ROWS, along, in_row};
use life_towers::site::map::{Lot, Point, SiteMap, inside, middle};
use life_towers::site::venture::{Account, Refusal, ShopDay, Trouble};
use life_towers::site::{Holding, Plan, Site, Stage, Venture, Village, usd};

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

/// Every mix of buildings and homes the player can ask for.
fn plans() -> Vec<Plan> {
    let mut out = Vec::new();
    for keep_school in [false, true] {
        for buildings in 1..=3 {
            for flats in [false, true] {
                for townhomes in 0..=site().townhomes.most {
                    let p = Plan { keep_school, buildings, flats, townhomes, ..Plan::default() }.sensible(site());
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn map() -> SiteMap {
    SiteMap::load(Path::new("assets/sites/deep-creek")).unwrap()
}

/// Points along a line, half a metre apart.
fn steps(line: &[Point]) -> Vec<Point> {
    let mut out = vec![line[0]];
    for w in line.windows(2) {
        let n = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / 0.5).ceil().max(1.0);
        out.extend((1..=n as usize).map(|k| k as f32 / n).map(|t| [w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])]));
    }
    out
}

/// Points all around a lot, and its middle.
fn rim(l: &Lot) -> Vec<Point> {
    let c = l.corners();
    let mut out = steps(&[c[0], c[1], c[2], c[3], c[0]]);
    out.push(l.at);
    out
}

fn gap(a: &Lot, b: &Lot) -> f32 {
    if rim(a).iter().any(|&p| inside(p, &b.corners())) || rim(b).iter().any(|&p| inside(p, &a.corners())) {
        return 0.0;
    }
    let near = |l: &Lot, ring: &Lot| {
        let c = ring.corners();
        rim(l).iter().map(|&p| along(p, &[c[0], c[1], c[2], c[3], c[0]])).fold(f32::MAX, f32::min)
    };
    near(a, b).min(near(b, a))
}

/// Which of these lines can be reached from the first, when lines closer than `near` join up?
fn joined(lines: &[Vec<Point>], near: impl Fn(usize, usize) -> f32) -> Vec<bool> {
    let mut seen = vec![false; lines.len()];
    let mut next = vec![0];
    seen[0] = true;
    while let Some(k) = next.pop() {
        for i in 0..lines.len() {
            if !seen[i] && steps(&lines[i]).iter().any(|&p| along(p, &lines[k]) < near(i, k)) {
                seen[i] = true;
                next.push(i);
            }
        }
    }
    seen
}

#[test]
fn everything_stands_on_the_plot() {
    let map = map();
    let edge = |p: Point| {
        let mut ring = map.plot.clone();
        ring.push(ring[0]);
        along(p, &ring)
    };
    for plan in plans() {
        let l = plan.layout(site());
        for b in l.shops.iter().chain(&l.rows).chain(&l.stalls).chain([&l.plaza]) {
            assert!(rim(b).iter().all(|&p| inside(p, &map.plot)), "{plan:?}: {b:?} is off the plot");
        }
        // Homes keep 24 ft from the neighbors.
        for r in &l.rows {
            assert!(rim(r).iter().all(|&p| edge(p) > 7.3), "{plan:?}: {r:?} is too near the edge");
        }
        // Roads only leave the plot where they join a public road.
        for p in l.roads.iter().flat_map(|r| steps(&r.line)) {
            assert!(inside(p, &map.plot) || p[0] > 64.0 || p[1] < -170.0, "{plan:?}: a road leaves the plot at {p:?}");
            assert!(!inside(p, &EMPTY_LOT), "{plan:?}: a road crosses the empty lot at {p:?}");
        }
    }
    assert!(POND.iter().all(|&p| inside(p, &map.plot)));
    assert_eq!(ROWS.iter().map(in_row).sum::<u32>(), site().townhomes.most);
    assert!(ROWS[..5].iter().all(|r| in_row(r) == site().townhomes.row));
    assert!(map.buildings.len() > 1000 && map.trees.len() > 5000);
    assert_eq!(map.ground.height.len(), map.ground.cells * map.ground.cells);
    // The empty lot is empty.
    assert!(!map.buildings.iter().any(|b| inside(middle(&b.outline), &EMPTY_LOT)));
}

#[test]
fn nothing_built_at_once_overlaps() {
    for plan in plans() {
        let l = plan.layout(site());
        let buildings: Vec<Lot> = l.shops.iter().chain(&l.rows).copied().collect();
        for (i, a) in buildings.iter().enumerate() {
            for b in &buildings[i + 1..] {
                assert!(gap(a, b) > 9.0, "{plan:?}: {a:?} and {b:?} are {} m apart", gap(a, b));
            }
        }
        let solid: Vec<Lot> = buildings.iter().chain([&l.plaza]).copied().collect();
        for s in &solid {
            assert!(rim(s).iter().all(|&p| l.to_road(p) > 0.9), "{plan:?}: a road runs into {s:?}");
            assert!(!rim(s).iter().any(|&p| inside(p, &POND)));
        }
        for (i, s) in l.stalls.iter().enumerate() {
            assert!(solid.iter().all(|b| gap(s, b) > 0.5), "{plan:?}: {s:?} is in a building");
            // Neighboring spaces touch, so look a little inside.
            let small = Lot { long: s.long - 0.2, deep: s.deep - 0.2, ..*s };
            assert!(l.stalls[i + 1..].iter().all(|o| (o.at[0] - s.at[0]).hypot(o.at[1] - s.at[1]) > 6.2 || !rim(&small).iter().any(|&p| inside(p, &o.corners()))), "{plan:?}: {s:?} overlaps another space");
            assert!(rim(&small).iter().all(|&p| l.to_road(p) > 0.0), "{plan:?}: a road runs over {s:?}");
            assert!(rim(&small).iter().all(|&p| l.to_walk(p) > 0.0), "{plan:?}: a sidewalk runs over {s:?}");
        }
    }
}

#[test]
fn roads_and_parking_join_the_main_road() {
    let map = map();
    let highway: Vec<&Vec<Point>> = map.roads.iter().filter(|r| r.name.as_deref() == Some("George Washington Highway")).map(|r| &r.line).collect();
    for plan in plans() {
        let l = plan.layout(site());
        let lines: Vec<Vec<Point>> = l.roads.iter().map(|r| r.line.clone()).collect();
        // The main street starts at the highway, whose edge is about 7 m from its middle.
        assert!(highway.iter().any(|h| along(lines[0][0], h) < 9.0), "the main street misses the highway");
        assert!(joined(&lines, |_, _| 0.5).iter().all(|&j| j), "{plan:?}: a road joins nothing");
        for s in &l.stalls {
            let front = [s.point(0.0, s.deep / 2.0 + 0.3), s.point(0.0, -s.deep / 2.0 - 0.3)];
            assert!(front.iter().any(|&p| l.to_road(p) < 0.0), "{plan:?}: no way into {s:?}");
        }
        // A road that stops is either at a public road or too short to need room to turn around.
        for (k, r) in l.roads.iter().enumerate() {
            for (end, other) in [(r.line[0], r.line.last().unwrap()), (*r.line.last().unwrap(), &r.line[0])] {
                let meets = lines.iter().enumerate().any(|(i, o)| i != k && along(end, o) < 0.5) || end == *other;
                let public = end[1] < -200.0 || highway.iter().any(|h| along(end, h) < 9.0);
                assert!(meets || public || steps(&r.line).len() < 100, "{plan:?}: road {k} stops dead at {end:?}");
            }
        }
        assert!(l.stalls.len() as f64 >= plan.stalls(site()), "{plan:?}: {} spaces of {}", l.stalls.len(), plan.stalls(site()));
    }
}

#[test]
fn sidewalks_reach_every_door() {
    for plan in plans() {
        let l = plan.layout(site());
        assert!(joined(&l.walks, |_, _| 1.0).iter().all(|&j| j), "{plan:?}: a sidewalk joins nothing: {:?}", joined(&l.walks, |_, _| 1.0));
        for b in l.shops.iter().chain(&l.rows).chain([&l.plaza]) {
            let near = rim(b).iter().map(|&p| l.to_walk(p)).fold(f32::MAX, f32::min);
            assert!(near < 1.0, "{plan:?}: {near} m from a sidewalk to {b:?}");
        }
        assert!(POND.iter().any(|&p| l.to_walk(p) < 2.0));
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
    assert!(odds(Plan { townhomes: 41, ..Plan::default() }) < odds(Plan::default()));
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
    let greedy = Plan { townhomes: 41, buildings: 3, free_land: true, city_park: true, local_first: false, keep_school: false, flats: true, odd: 0 };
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
    let (mut h, mut g) = Holding::begin(site(), 7);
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
        h.step(&mut g);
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
    let (mut h, mut g) = Holding::begin(site(), 500);
    for _ in 0..12 * 365 {
        match g.venture.stage {
            Stage::Planning | Stage::Refused => drop(g.venture.submit()),
            Stage::Ready => g.venture.close_loan().unwrap(),
            _ => {}
        }
        if g.venture.trouble.is_some() {
            g.venture.ask_for_time().or_else(|_| g.venture.rescue()).unwrap();
        }
        h.step(&mut g);
        if g.venture.opened.is_some_and(|d| g.venture.day == d + 5) {
            break;
        }
    }
    let share = g.venture.shops.let_bays as f64 / g.venture.shops.bays as f64;
    assert!(g.venture.prelet > 0.2 && share > 0.8 * g.venture.prelet, "{share} let, {} signed", g.venture.prelet);
}

/// A village a few years after opening whose building loan has been swapped for a long-term one.
fn settled(seed: u64, plan: Plan) -> (Holding, Village) {
    let (mut h, mut g) = Holding::begin(site(), seed);
    g.venture.revise(plan).unwrap();
    g.venture.borrow_at_most(0.55).unwrap();
    g.venture.set_reserve(0.03).unwrap();
    for _ in 0..20 * 365 {
        match g.venture.stage {
            Stage::Planning | Stage::Refused => drop(g.venture.submit()),
            Stage::Ready => g.venture.close_loan().unwrap(),
            Stage::Open => drop(g.venture.refinance()),
            _ => {}
        }
        if g.venture.trouble.is_some() {
            g.venture.ask_for_time().or_else(|_| g.venture.rescue()).unwrap();
        }
        if g.venture.stage == Stage::Open && !g.venture.can_refinance() && g.venture.trouble.is_none() {
            return (h, g);
        }
        h.step(&mut g);
    }
    panic!("never settled: {:?}", g.venture.stage);
}

#[test]
fn a_third_building_can_follow_after_opening_day() {
    let (mut h, mut g) = settled(7, Plan::default());
    let v = &g.venture;
    let plain = v.plan.with_building(false);
    let (cheap, dear) = (v.quote(plain), v.quote(v.plan.with_building(true)));
    assert!(cheap.cost > usd(3e6) && dear.cost > cheap.cost, "{cheap:?}");
    assert_eq!((plain.flat_count(site()), v.plan.flat_count(site())), (24, 24));
    assert_eq!(cheap.loan + cheap.you + cheap.investors, cheap.cost);
    let (cash, paid, bays) = (v.balance(Account::Holding), v.you.paid_in, v.bays());
    g.venture.add(plain).unwrap();
    assert_eq!((cash - g.venture.balance(Account::Holding), g.venture.you.paid_in - paid), (cheap.you, cheap.you));
    assert_eq!(g.venture.add(plain), Err(Refusal::Works));
    assert_eq!(g.venture.sell(), Err(Refusal::Works));
    let start = g.venture.day;
    while g.venture.addition.is_some() {
        h.step(&mut g);
        assert_eq!(g.venture.imbalance(), 0, "day {}", g.venture.day);
        assert!(g.venture.works.owed <= g.venture.works.limit);
        assert!(g.venture.day < start + 3 * 365, "{:?}", g.venture.addition);
    }
    assert!(g.venture.day >= start + cheap.days);
    assert_eq!((g.venture.plan, g.venture.bays()), (plain, bays + 8));
    let owed = g.venture.works.owed;
    assert!(owed > cheap.loan / 2, "{owed}");
    for _ in 0..5 {
        h.step(&mut g);
    }
    assert_eq!(g.world.portfolio().suites, g.venture.bays());
    // Nothing more fits, and the new loan goes the way of the first.
    assert_eq!(g.venture.can_add(g.venture.plan.with_building(false)), Err(Refusal::NoRoom));
    for _ in 0..5 * 365 {
        if g.venture.works.owed == 0 || g.venture.stage != Stage::Open {
            break;
        }
        let _ = g.venture.refinance();
        if g.venture.trouble.is_some() {
            g.venture.ask_for_time().or_else(|_| g.venture.rescue()).unwrap();
        }
        h.step(&mut g);
        assert_eq!(g.venture.imbalance(), 0);
    }
    assert_eq!((g.venture.stage, g.venture.works.owed), (Stage::Open, 0));
}

#[test]
fn more_homes_pay_off_the_loan_they_were_built_with() {
    let (mut h, mut g) = settled(7, kept());
    let more = g.venture.plan.with_row(site());
    let q = g.venture.quote(more);
    assert!(q.sales > q.cost / 2 && q.rent == 0, "{q:?}");
    g.venture.add(more).unwrap();
    let mut most = 0;
    for _ in 0..6 * 365 {
        h.step(&mut g);
        assert_eq!(g.venture.imbalance(), 0);
        most = most.max(g.venture.works.owed);
        if g.venture.homes_sold as u32 == more.townhomes {
            break;
        }
    }
    assert_eq!(g.venture.plan.townhomes, 36);
    assert!(most > 0 && g.venture.works.owed == 0, "{most} {}", g.venture.works.owed);
}

#[test]
fn nothing_is_added_on_a_first_loan_or_an_empty_purse() {
    let mut v = Venture::new(site(), 5);
    to_opening(&mut v);
    let more = v.plan.with_building(false);
    assert_eq!(v.add(more), Err(Refusal::FirstLoan));
    // Trees and markets do not have to wait for the bank, but happen only once at a time.
    let support = v.goodwill;
    v.plant_trees().unwrap();
    v.hold_market().unwrap();
    assert!(v.goodwill > support);
    assert_eq!((v.plant_trees(), v.hold_market()), (Err(Refusal::Already), Err(Refusal::Already)));
    assert_eq!(v.imbalance(), 0);
    let mut early = Venture::new(site(), 5);
    assert_eq!(early.add(more), Err(Refusal::NotNow));
}

#[test]
fn a_new_building_nobody_rents_can_sink_the_whole_village() {
    let mut v = settled(7, Plan::default()).1.venture;
    v.add(v.plan.with_building(false)).unwrap();
    v.swing = -1.2;
    let holding = v.balance(Account::Holding);
    for _ in 0..12 * 365 {
        v.flats_let = 0.0;
        v.step(ShopDay { bays: v.bays(), ..ShopDay::default() });
        assert_eq!(v.imbalance(), 0);
        if v.stage == Stage::Lost {
            break;
        }
    }
    assert_eq!((v.stage, v.debt(), v.behind()), (Stage::Lost, 0, 0));
    assert!(v.addition.is_none() && v.balance(Account::Holding) >= 0 && v.balance(Account::Holding) <= holding + usd(3e5));
}

#[test]
fn an_empty_shop_can_be_improved() {
    use life_towers::site::village::Work;
    let (mut h, mut g) = settled(7, Plan::default());
    for _ in 0..10 * 365 {
        if let Some(&shop) = g.shops().iter().find(|&&v| g.world.lettable(v)) {
            let cost = g.to_dollars(g.improve_cost(shop, Work::Fit(life_towers::Sector::AmenityCafe)).unwrap());
            assert!(cost > usd(10_000.0) && cost < usd(1e6), "{cost}");
            g.improve(shop, Work::Fit(life_towers::Sector::AmenityCafe)).unwrap();
            assert!(!g.world.lettable(shop), "the builders are in");
            for _ in 0..40 {
                h.step(&mut g);
                assert_eq!(g.venture.imbalance(), 0);
            }
            return;
        }
        h.step(&mut g);
    }
    panic!("no shop was ever empty");
}

/// A day on which every shop is let at the rent the village was planned with.
fn full(v: &Venture) -> ShopDay {
    let rent = usd(v.bays() as f64 * site().shops.bay * site().shops.rent / 365.0);
    ShopDay { net: rent, rent, let_bays: v.bays(), bays: v.bays() }
}

#[test]
fn shop_rents_keep_up_with_other_prices() {
    let (_, mut g) = Holding::begin(site(), 7);
    let (rent, home) = (g.to_dollars(1_000_000), g.venture.home_price());
    g.venture.day = 10 * 365;
    let (later, home_later) = (g.to_dollars(1_000_000), g.venture.home_price());
    assert!((later as f64 / rent as f64 - home_later / home).abs() < 1e-6, "{rent} became {later}");
    assert!(later > rent * 6 / 5);
}

#[test]
fn giving_up_hands_over_the_shops() {
    let (mut h, mut g) = Holding::begin(site(), 7);
    for _ in 0..20 * 365 {
        match g.venture.stage {
            Stage::Planning | Stage::Refused => drop(g.venture.submit()),
            Stage::Ready => g.venture.close_loan().unwrap(),
            _ => {}
        }
        if g.venture.trouble.is_some() {
            g.venture.ask_for_time().or_else(|_| g.venture.rescue()).unwrap();
        }
        h.step(&mut g);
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

#[test]
fn a_bank_that_paid_for_a_new_building_can_still_take_the_village() {
    let mut v = settled(7, Plan::default()).1.venture;
    // Only the loan for the new building is left to pay.
    v.loan = Default::default();
    v.add(v.plan.with_building(false)).unwrap();
    for _ in 0..12 * 365 {
        v.flats_let = 0.0;
        v.step(ShopDay { bays: v.bays(), ..ShopDay::default() });
        assert_eq!(v.imbalance(), 0);
        if v.stage == Stage::Lost {
            break;
        }
    }
    assert_eq!((v.stage, v.debt()), (Stage::Lost, 0));
}
