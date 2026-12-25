//! Any empty lot as a place to build. The lots here are made up, because the real list may not be
//! shared; where there is one, every lot on it is checked too.

use std::path::Path;

use life_towers::city::{City, CityData, Lot, LotUse, Project};
use life_towers::site::layout::along;
use life_towers::site::lots::{Ground, No};
use life_towers::site::map::{self, Point, inside};
use life_towers::site::venture::Account;
use life_towers::site::{Holding, Plan, Site, Stage, Village};

fn slug() -> &'static str {
    &Site::deep_creek().city
}

fn city() -> City {
    City::new(CityData::named(slug()).unwrap(), 1)
}

/// A lot with this edge beside a street that runs along the x axis.
fn lot(id: &str, used_for: LotUse, ring: &[Point]) -> Lot {
    let at = city().data.local(Site::deep_creek().at);
    let zone = city().data.zone_at(at);
    let street = vec![[-300.0, 0.0], [-20.0, 0.0], [300.0, 0.0]];
    Lot { id: id.into(), key: 1, used_for, hectares: map::area(ring).abs() as f64 / 1e4, at, zone, ring: ring.to_vec(), streets: vec![("Test St".into(), street)], taken: None }
}

fn block(wide: f32, deep: f32) -> Vec<Point> {
    vec![[0.0, 9.0], [wide, 9.0], [wide, 9.0 + deep], [0.0, 9.0 + deep]]
}

fn full(s: &Site) -> Plan {
    Plan { buildings: 9, townhomes: 999, ..Plan::default() }.sensible(s)
}

/// Every rule a layout has to keep, or what is wrong with it.
fn check(s: &Site, plan: &Plan, used_for: LotUse) -> Result<(), String> {
    let (l, g): (_, &Ground) = (plan.layout(s), s.lot.as_ref().unwrap());
    let homes: u32 = l.rows.iter().map(life_towers::site::layout::in_row).sum();
    if (l.shops.len() as u32, homes) != (plan.buildings, plan.townhomes) {
        return Err(format!("{} buildings and {homes} homes are drawn for {plan:?}", l.shops.len()));
    }
    if (used_for == LotUse::Shops) != (homes == 0) {
        return Err("built for something else than the lot is meant for".into());
    }
    if (l.stalls.len() as f64) < plan.stalls(s) {
        return Err(format!("{} spaces of {}", l.stalls.len(), plan.stalls(s)));
    }
    let all: Vec<_> = l.shops.iter().chain(&l.rows).chain(&l.stalls).collect();
    for (i, a) in all.iter().enumerate() {
        if !a.corners().iter().all(|&c| inside(c, &g.ring)) {
            return Err(format!("{a:?} is off the lot"));
        }
        if a.corners().iter().any(|&c| l.to_road(c) < -0.05) {
            return Err(format!("{a:?} stands on the road"));
        }
        for b in all[i + 1..].iter().filter(|b| (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]) < 0.5 * (a.long + a.deep + b.long + b.deep)) {
            for u in -4..=4 {
                for v in -4..=4 {
                    if inside(a.point(a.long * u as f32 / 8.2, a.deep * v as f32 / 8.2), &b.corners()) {
                        return Err(format!("{a:?} overlaps {b:?}"));
                    }
                }
            }
        }
    }
    if !l.stalls.iter().all(|a| a.corners().iter().any(|&c| l.to_road(c) < 0.1)) {
        return Err("a parking space does not open onto a road".into());
    }
    // The last road drawn is the driveway, and it starts on a real street.
    let drive = l.roads.last().unwrap();
    if g.streets.iter().map(|w| along(drive.line[0], &w.1)).fold(f32::MAX, f32::min) > 0.6 {
        return Err("the driveway does not reach a street".into());
    }
    if l.roads.iter().any(|r| along(r.line[0], &drive.line) > 0.1) {
        return Err("a road does not join the driveway".into());
    }
    // Shops can be entered from either long side, homes from the front.
    let doors = l.shops.iter().map(|b| [b.point(0.0, b.deep / 2.0), b.point(0.0, -b.deep / 2.0)]).chain(l.rows.iter().map(|r| [r.point(0.0, -r.deep / 2.0); 2]));
    for d in doors {
        if l.to_walk(d[0]).min(l.to_walk(d[1])) > 7.0 {
            return Err("no sidewalk near a door".into());
        }
    }
    let joined = |w: &Vec<Point>| l.walks.iter().filter(|o| *o != w).any(|o| w.iter().any(|&p| along(p, o) < 0.1));
    if l.walks.len() > 1 && !l.walks.iter().all(joined) {
        return Err("a sidewalk leads nowhere".into());
    }
    Ok(())
}

fn every_plan(s: &Site, used_for: LotUse) {
    let top = full(s);
    let plans = (1..=top.buildings).map(|b| Plan { buildings: b, ..top }).chain((1..=top.townhomes).map(|n| Plan { townhomes: n, ..top }.sensible(s)));
    for p in plans {
        check(s, &p, used_for).unwrap_or_else(|e| panic!("{}: {e}", s.id));
    }
}

#[test]
fn what_fits_depends_on_the_lot() {
    let c = city();
    let on = |used_for, ring: &[Point]| Site::on_lot(slug(), &c, &lot("a", used_for, ring));
    let small = on(LotUse::Shops, &block(55.0, 45.0)).unwrap();
    let large = on(LotUse::Shops, &block(120.0, 100.0)).unwrap();
    assert!(small.shops.most == 1 && large.shops.most > 1, "{} and {}", small.shops.most, large.shops.most);
    assert!(large.land.price > small.land.price);
    assert_eq!((small.townhomes.most, full(&small).townhomes), (0, 0));
    let homes = on(LotUse::Homes, &block(70.0, 80.0)).unwrap();
    assert_eq!((full(&homes).buildings, full(&homes).townhomes, homes.townhomes.most), (0, homes.townhomes.most, homes.townhomes.most));
    assert!(homes.townhomes.most >= 6);
    for (s, used_for) in [(&small, LotUse::Shops), (&large, LotUse::Shops), (&homes, LotUse::Homes)] {
        every_plan(s, used_for);
    }
    // A slanted lot with a corner cut off, and one whose street is on its other side.
    let slanted: Vec<Point> = vec![[-50.0, -8.0], [-70.0, -90.0], [30.0, -110.0], [60.0, -60.0], [40.0, -8.0]];
    for used_for in [LotUse::Shops, LotUse::Homes] {
        every_plan(&on(used_for, &slanted).unwrap(), used_for);
    }
}

#[test]
fn a_lot_that_cannot_be_built_on_says_why() {
    let mut c = city();
    let why = |l: &Lot, c: &City| Site::on_lot(slug(), c, l).err();
    let good = lot("a", LotUse::Shops, &block(60.0, 60.0));
    assert_eq!(why(&good, &c), None);
    assert_eq!(why(&lot("b", LotUse::Shops, &block(20.0, 20.0)), &c), Some(No::TooSmall));
    assert_eq!(why(&lot("c", LotUse::Homes, &block(400.0, 400.0)), &c), Some(No::TooBig));
    let mut away = good.clone();
    away.streets[0].1.iter_mut().for_each(|p| p[1] -= 80.0);
    assert_eq!(why(&away, &c), Some(No::NoStreet));
    c.lots = vec![good];
    assert!(c.claim("a"));
    assert_eq!(why(&c.lots[0], &c), Some(No::Taken));
    assert_eq!(Site::on_lot("nowhere", &c, &away).err(), Some(No::Prices));
}

#[test]
fn a_better_place_costs_and_earns_more() {
    let c = city();
    let place = |zone: usize| {
        let mut l = lot("a", LotUse::Shops, &block(60.0, 60.0));
        (l.at, l.zone) = (c.data.zones[zone].at, zone);
        Site::on_lot(slug(), &c, &l).unwrap()
    };
    let mine = || (0..c.data.zones.len()).filter(|&i| c.data.zones[i].inside);
    let trade = |i: &usize| c.trade(c.data.zones[*i].at);
    let best = place(mine().max_by(|a, b| trade(a).total_cmp(&trade(b))).unwrap());
    let worst = place(mine().min_by(|a, b| trade(a).total_cmp(&trade(b))).unwrap());
    assert!(best.shops.rent > 1.1 * worst.shops.rent && best.land.price > 1.1 * worst.land.price);
    // The same shop pays the same in the simulation, so its rent in dollars follows the rate.
    let each = |s: &Site| s.economy.credit / (s.shops.rent * s.shops.bay);
    assert!((each(&best) / each(Site::deep_creek()) - 1.0).abs() < 1e-9);
}

/// Press the obvious button in every project.
fn round(h: &mut Holding, here: &mut Village) {
    let back = here.number;
    for number in 0..h.projects(here).len() as u32 {
        h.go(here, number);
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
    }
    h.go(here, back);
}

/// Deep Creek first, then a lot with shops and one with homes.
fn three(seed: u64) -> (Holding, Village) {
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), seed);
    let mut lots = vec![lot("s", LotUse::Shops, &block(60.0, 60.0)), lot("h", LotUse::Homes, &block(70.0, 80.0))];
    lots.iter_mut().for_each(|l| l.key = 3);
    h.list_lots(&here, lots.clone());
    for l in lots {
        let site = h.on_lot(&here, &l).unwrap();
        h.start(&mut here, site).unwrap();
        assert_eq!(h.on_lot(&here, &h.city(&here).lots.iter().find(|o| o.id == l.id).unwrap().clone()).err(), Some(No::Taken));
    }
    (h, here)
}

#[test]
fn projects_on_empty_lots_run_beside_the_first_and_share_its_city() {
    let (mut h, mut here) = three(3);
    assert_eq!(h.city(&here).free_lots().count(), 0);
    let mut opened = 0;
    for day in 0..9 * 365 {
        round(&mut h, &mut here);
        h.step(&mut here);
        assert_eq!(h.imbalance(&here), 0, "day {day}");
        opened = h.projects(&here).iter().filter(|v| v.venture.opened.is_some()).count();
    }
    assert_eq!(opened, 3);
    assert_eq!(h.city(&here).month, 9 * 365 / 30, "one city, which moves once a month");
    // The homes are sold, so that project is finished, and it paid its bank.
    h.go(&mut here, 2);
    let v = &here.venture;
    assert_eq!((v.stage, v.debt(), v.homes_sold as u32), (Stage::Sold, 0, v.plan.townhomes), "{:?}", v.news.last());
    assert!(v.you.received > 0 && v.months.iter().all(|m| m.day >= v.begun));
}

#[test]
fn which_lot_is_on_screen_changes_nothing() {
    let run = |peek: bool| {
        let (mut h, mut here) = three(7);
        for day in 0..5 * 365u32 {
            round(&mut h, &mut here);
            if peek && day % 11 == 0 {
                h.go(&mut here, day / 11 % 3);
            }
            h.step(&mut here);
        }
        let cash = here.venture.balance(Account::Holding);
        (cash, h.city(&here).people(), h.projects(&here).iter().map(|v| (v.venture.day, v.venture.debt(), v.venture.you.received, v.venture.news.len())).collect::<Vec<_>>())
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn neighbors_of_one_project_shop_in_the_other() {
    let mut c = city();
    let at = c.data.local(Site::deep_creek().at);
    let (shops, homes) = (c.place(at), c.place(at));
    let before = c.custom(shops);
    c.update(homes, Project { households: 400.0, shops: 0.0 });
    assert!((0..before.len()).all(|s| c.custom(shops)[s] > before[s]));
    c.update(homes, Project { households: 0.0, shops: 60_000.0 });
    assert!((0..before.len()).all(|s| c.custom(shops)[s] < before[s]), "and shops nearby take customers away");
}

#[test]
fn every_city_has_prices_of_its_own() {
    let home = Site::deep_creek();
    let mut seen = Vec::new();
    for (name, _) in CityData::all() {
        let c = City::new(CityData::named(name).unwrap(), 1);
        for used_for in [LotUse::Shops, LotUse::Homes] {
            let mut l = lot("a", used_for, &block(70.0, 80.0));
            (l.at, l.zone) = (c.data.zones[0].at, 0);
            let s = Site::on_lot(name, &c, &l).unwrap_or_else(|e| panic!("{name}: {e}"));
            every_plan(&s, used_for);
            assert!(s.city == *name && s.land.price > 0.0);
            // The place the figures are from has to be in the city.
            assert!(c.data.zones[c.data.zone_at(c.data.local(s.at))].inside || s.city == home.city, "{name}: {:?}", s.at);
            // The same shop pays the same in the simulation, so its rent in dollars follows the rate.
            if used_for == LotUse::Shops {
                let each = |s: &Site| s.economy.credit / (s.shops.rent * s.shops.bay);
                assert!((each(&s) / each(home) - 1.0).abs() < 1e-3, "{name}: economy.credit does not go with shops.rent");
            } else {
                seen.push((s.partners.college.name.clone(), s.site.property_tax.to_bits()));
            }
        }
    }
    let all = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), all, "two cities with the same settings");
}

/// Looking at a city for the first time after some years shows what it would have been anyway, and
/// changes nothing for the projects.
#[test]
fn it_makes_no_difference_when_a_city_is_opened() {
    let far = "leland-nc";
    let run = |on: u32| {
        let (mut h, mut here) = three(5);
        for day in 0..4 * 365u32 {
            if day == on {
                h.open(&here, far, || vec![Lot { zone: 0, ..lot("far", LotUse::Homes, &block(70.0, 80.0)) }]);
            }
            round(&mut h, &mut here);
            h.step(&mut here);
        }
        let c = h.city_named(far).unwrap();
        (c.month, c.places.clone(), c.votes.clone(), c.lots.clone(), here.venture.balance(Account::Holding), h.city(&here).people())
    };
    let first = run(0);
    assert_eq!(first.0, 4 * 365 / 30);
    assert!(first == run(700) && first == run(1000));
}

/// One player, two cities: the money is shared and nothing else.
#[test]
fn a_project_abroad_runs_beside_the_first() {
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), 3);
    let abroad = "auckland-nz";
    let mut l = lot("h", LotUse::Homes, &block(70.0, 80.0));
    (l.at, l.zone) = (CityData::named(abroad).unwrap().zones[0].at, 0);
    h.open(&here, abroad, || vec![l.clone()]);
    let site = h.on_lot_in(abroad, &here, &l).unwrap();
    h.start(&mut here, site).unwrap();
    assert_eq!((here.venture.site.city.as_str(), h.city(&here).free_lots().count()), (abroad, 0));
    for day in 0..6 * 365 {
        round(&mut h, &mut here);
        h.step(&mut here);
        assert_eq!(h.imbalance(&here), 0, "day {day}");
    }
    assert_eq!(here.venture.stage, Stage::Sold, "{:?}", here.venture.news.last());
    assert!(h.projects(&here)[0].venture.opened.is_some());
}

/// Only where the lists have been made (`tools/make_city.py --lots`).
#[test]
fn every_real_lot_that_fits_keeps_the_rules() {
    CityData::all().iter().for_each(|c| real_lots(c.0));
}

fn real_lots(slug: &str) {
    let file = format!("assets/cities/{slug}/lots.csv");
    if !Path::new(&file).exists() {
        return;
    }
    let c = City::new(CityData::named(slug).unwrap(), 1);
    let lots = c.data.lots(Path::new(&file)).unwrap();
    // A list made before the city's own file has every lot in the wrong place. In a town that shows,
    // because only the lots within its limits are listed.
    let land: Vec<_> = c.data.zones.iter().map(|z| &z.outline).chain(&c.data.limits).collect();
    let lost = lots.iter().filter(|l| !land.iter().any(|o| inside([l.at[0] as f32, l.at[1] as f32], o))).count();
    assert!(c.data.limits.is_empty() || lost * 200 <= lots.len(), "{slug}: {lost} lots are outside the town, so make the list again as README.md says");
    let (mut fits, mut wrong) = (0, Vec::new());
    for l in lots {
        let Ok(s) = Site::on_lot(slug, &c, &l) else { continue };
        fits += 1;
        if let Err(e) = check(&s, &full(&s), l.used_for) {
            wrong.push(format!("{}: {e}", l.id));
        }
    }
    assert!(fits > 50, "{slug}: {fits} lots can be built on");
    assert!(wrong.is_empty(), "{slug}: {} of {fits}: {:#?}", wrong.len(), &wrong[..wrong.len().min(8)]);
}
