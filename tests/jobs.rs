//! Buildings for other companies: what is on offer, what a job pays, and what the contracts bring in later years.

use life_towers::city::{CityData, Lot, LotUse};
use life_towers::site::jobs::{Kind, Step};
use life_towers::site::saved::{self, Card};
use life_towers::site::venture::{Account, MONTH, Refusal};
use life_towers::site::{Contract, Holding, Offer, Site, Village, dollars};
use rayon::prelude::*;

const YEAR: u32 = 12 * MONTH;

fn begin(seed: u64, cities: &[&str]) -> (Holding, Village) {
    let (mut h, here) = Holding::begin(Site::corner_lot(), seed);
    cities.iter().for_each(|c| h.open(&here, c, Vec::new));
    (h, here)
}

fn all_cities() -> Vec<&'static str> {
    CityData::all().iter().map(|c| c.0).collect()
}

fn days(h: &mut Holding, here: &mut Village, days: u32) {
    (0..days).for_each(|_| drop(h.step(here)));
}

fn every_offer(h: &Holding, here: &Village, cities: &[&str]) -> Vec<Offer> {
    cities.iter().flat_map(|c| h.job_offers(here, c)).collect()
}

#[test]
fn what_is_on_offer_depends_on_nothing_the_player_does() {
    let cities = all_cities();
    let (mut early, mut one) = begin(11, &cities);
    let (mut late, mut two) = begin(11, &[]);
    days(&mut late, &mut two, 40 * MONTH);
    cities.iter().for_each(|c| late.open(&two, c, Vec::new));
    let mut seen = 0;
    for _ in 0..40 {
        // One player looks every month, and the other not until the end.
        seen += every_offer(&early, &one, &cities).len();
        days(&mut early, &mut one, MONTH);
    }
    assert!(seen > 50, "only {seen}");
    assert_eq!(every_offer(&early, &one, &cities), every_offer(&late, &two, &cities));
}

#[test]
fn a_game_without_jobs_plays_as_if_there_were_none() {
    let play = |look: bool| {
        let (mut h, mut here) = begin(5, &["leland-nc"]);
        let _ = here.venture.submit();
        for _ in 0..30 {
            if look {
                for o in h.job_offers(&here, "leland-nc") {
                    for c in Contract::ALL {
                        let _ = (h.can_sign(&here, &o, c), h.job_odds(&here, &o, c));
                    }
                }
            }
            days(&mut h, &mut here, MONTH);
        }
        (here.venture.balance(Account::Holding), here.venture.news.clone(), h.city_named("leland-nc").unwrap().lots.len(), h.jobs)
    };
    let (a, b) = (play(false), play(true));
    assert!(a == b && a.3.all.is_empty());
}

#[test]
fn every_offer_is_a_deal_that_somebody_could_want() {
    let cities = all_cities();
    let mut kinds = [0; 5];
    for seed in 0..4 {
        let (mut h, mut here) = begin(100 + seed, &cities);
        for _ in 0..24 {
            for o in every_offer(&h, &here, &cities) {
                kinds[Kind::ALL.iter().position(|k| *k == o.kind).unwrap()] += 1;
                let (r, f) = (h.jobs.rules, dollars(o.fee) / dollars(o.cost));
                assert!((0.034..0.06).contains(&f), "{o:?}: a fee of {f}");
                assert!((100.0..900.0).contains(&(dollars(o.cost) / o.size)), "{o:?}");
                assert!(o.land > 0 && o.rent > 0 && (150..900).contains(&o.days), "{o:?}");
                assert!(!o.address.is_empty() && !o.client.is_empty());
                for c in Contract::ALL.into_iter().filter(|&c| o.has(r, c)) {
                    let t = o.terms(r, c);
                    // The people are always paid for if nothing goes wrong, and each contract pays something later.
                    assert!(t.fee >= t.staff && t.yearly > 0 || c == Contract::Share && t.at_sale > 0, "{o:?} {c:?} {t:?}");
                    assert_eq!(t.cash > 0, c == Contract::Land);
                }
                let (manage, land) = (o.terms(r, Contract::Manage), o.terms(r, Contract::Land));
                assert!(land.yearly > manage.yearly - manage.yearly_staff, "whoever brings money earns more a year");
                if o.has(r, Contract::Share) {
                    assert!(o.terms(r, Contract::Share).fee < manage.fee, "a share is paid for with a smaller fee");
                }
            }
            days(&mut h, &mut here, MONTH);
        }
    }
    assert!(kinds.iter().all(|&k| k > 0), "{kinds:?}");
}

/// Sign everything that comes up, with each contract in turn, and see to nothing.
fn grab(h: &mut Holding, here: &mut Village, cities: &[&str], most: usize) {
    for o in every_offer(h, here, cities) {
        let turn = h.jobs.all.len();
        if turn < most
            && let Some(c) = (0..3).map(|k| Contract::ALL[(turn + k) % 3]).find(|&c| h.can_sign(here, &o, c).is_ok())
        {
            h.sign(here, &o, c).unwrap();
        }
    }
}

#[test]
fn money_balances_every_day_until_the_last_contract_is_over() {
    (0..6u64).into_par_iter().for_each(|seed| {
        let cities = all_cities();
        let (mut h, mut here) = begin(40 + seed, &cities);
        let mut said = 0;
        for day in 0..32 * YEAR {
            if day % MONTH == 0 {
                grab(&mut h, &mut here, &cities, 24);
            }
            if day % 97 == 0 {
                for number in 0..h.jobs.all.len() as u32 {
                    let _ = h.hurry(&mut here, number);
                    let _ = h.hand_to_helper(&mut here, number, day % 2 == 0);
                    // Some are sold after a while.
                    if number % 4 == 3 && h.jobs.all[number as usize].began.is_some_and(|b| day > b + 4 * YEAR) {
                        let (before, price) = (here.venture.balance(Account::Holding), h.job_price(&here, number));
                        if let Ok(got) = h.sell_job(&mut here, number) {
                            assert_eq!((Some(got), here.venture.balance(Account::Holding)), (price, before + got));
                        }
                    }
                }
            }
            said += h.step(&mut here).iter().filter(|w| w.from.is_none()).count();
            assert_eq!(h.imbalance(&here), 0, "seed {seed}, day {day}");
            assert!(here.venture.balance(Account::Holding) >= 0);
        }
        assert!(h.jobs.all.len() == 24 && said > 40, "seed {seed}: {} jobs, {said} words", h.jobs.all.len());
        let made: i64 = h.jobs.all.iter().map(|j| j.made).sum();
        assert_eq!(made, h.jobs.made());
        // Some of them run out of money with that many at once.
        assert!(h.jobs.all.iter().any(|j| !j.runs()) && h.jobs.finished() > 3, "seed {seed}: {} finished", h.jobs.finished());
    });
}

#[test]
fn a_loaded_game_goes_on_with_its_jobs() {
    let card = || Card { company: "Oak & Sons".into(), place: "Corner".into(), projects: 1, date: "1 Jan 2027".into(), stage: "Open".into(), open: true, building: false, homes: false, cash: 5, economy: "Normal".into(), bank: "No loan yet".into(), trouble: false };
    let text = |h: &Holding, here: &Village| saved::write(&card(), here.venture.plan, h, here);
    (0..4u64).into_par_iter().for_each(|seed| {
        let cities = ["leland-nc", "chesapeake-va", "auckland-nz"];
        let (mut h, mut here) = begin(70 + seed, &cities);
        for part in 0..24 {
            grab(&mut h, &mut here, &cities, 9);
            let kept = text(&h, &here);
            let mut game = saved::read(&saved::zip(&kept).unwrap()[..]).unwrap();
            assert!(text(&game.holding, &game.here) == kept, "seed {seed}, part {part}: it comes back as it was");
            assert_eq!(every_offer(&game.holding, &game.here, &cities), every_offer(&h, &here, &cities));
            days(&mut h, &mut here, 200);
            days(&mut game.holding, &mut game.here, 200);
            assert!(text(&game.holding, &game.here) == text(&h, &here), "seed {seed}, part {part}: it goes on as it would have");
        }
        assert!(h.jobs.finished() > 3, "seed {seed}");
    });
}

/// A game in which the player has just signed this contract.
fn signed(contract: Contract, seed: u64) -> (Holding, Village, u32) {
    let cities = all_cities();
    let (mut h, mut here) = begin(seed, &cities);
    loop {
        if let Some(o) = every_offer(&h, &here, &cities).into_iter().find(|o| h.can_sign(&here, o, contract).is_ok()) {
            let number = h.sign(&mut here, &o, contract).unwrap();
            return (h, here, number);
        }
        days(&mut h, &mut here, MONTH);
    }
}

#[test]
fn the_fee_comes_in_stages_and_trouble_never_costs_more_than_all_of_it() {
    let mut cut = 0;
    for seed in 0..60 {
        let (mut h, mut here, n) = signed(Contract::Manage, 200 + seed);
        let (r, n) = (h.jobs.rules, n as usize);
        let fee = h.jobs.all[n].offer.fee;
        assert_eq!(h.jobs.all[n].paid, (fee as f64 * r.work.start).round() as i64);
        let mut before = 0;
        while h.jobs.all[n].step == Step::Building {
            assert!(h.jobs.all[n].paid >= before && h.jobs.all[n].paid as f64 <= fee as f64 * (1.0 - r.work.finish) + 1.0);
            before = h.jobs.all[n].paid;
            days(&mut h, &mut here, 1);
        }
        let j = &h.jobs.all[n];
        let Some(opened) = j.opened else { continue };
        let (over, late) = j.lost(r, opened);
        assert_eq!(j.paid, fee - over - late);
        assert!(j.paid >= 0 && over == (j.extra - j.offer.spare).clamp(0, fee));
        assert_eq!(late > 0, opened > j.promised && over < fee);
        cut += (over + late > 0) as u32;
    }
    assert!((10..50).contains(&cut), "{cut} of 60 lost part of their fee");
}

#[test]
fn large_buildings_go_to_those_who_have_built_before() {
    let cities = all_cities();
    let (mut h, mut here) = begin(9, &cities);
    let mut large = None;
    while large.is_none() {
        days(&mut h, &mut here, MONTH);
        large = every_offer(&h, &here, &cities).into_iter().find(|o| o.size > h.trusted_with(&here));
    }
    let large = large.unwrap();
    let no = h.can_sign(&here, &large, Contract::Manage).unwrap_err();
    assert!(matches!(no, Refusal::TooBig { have: 0, need: 1.. }), "{no}");
    assert_eq!(h.sign(&mut here, &large, Contract::Manage), Err(no));
    // Offers go to somebody else after a while.
    days(&mut h, &mut here, 6 * MONTH);
    assert_eq!(h.sign(&mut here, &large, Contract::Manage), Err(Refusal::Gone));
    let (h, here, _) = {
        let (mut h, mut here, n) = signed(Contract::Manage, 9);
        while h.jobs.all[n as usize].step == Step::Building {
            days(&mut h, &mut here, 1);
        }
        (h, here, n)
    };
    assert!(h.finished(&here) == h.jobs.finished() && h.trusted_with(&here) > 8_000.0);
}

#[test]
fn jobs_take_the_players_time() {
    let (mut h, mut here, n) = signed(Contract::Manage, 14);
    assert_eq!((h.busy(&here), h.care(&here)), (1.0, 1.0));
    h.hand_to_helper(&mut here, n, true).unwrap();
    assert_eq!(h.busy(&here), 0.0);
    h.hand_to_helper(&mut here, n, false).unwrap();
    while h.jobs.all[n as usize].step == Step::Building {
        days(&mut h, &mut here, 1);
    }
    assert_eq!(h.busy(&here), h.jobs.rules.manage.time);
    h.stop_managing(&mut here, n).unwrap();
    assert_eq!((h.busy(&here), h.jobs.all[n as usize].runs()), (0.0, false));
    assert_eq!(h.stop_managing(&mut here, n), Err(Refusal::NotNow));
}

#[test]
fn whoever_keeps_the_land_gets_the_building_in_the_end() {
    let mut yours = 0;
    for seed in 0..8 {
        let (mut h, mut here, n) = signed(Contract::Land, 300 + seed);
        let (n, land) = (n as usize, h.jobs.all[n as usize].offer.land);
        assert!(h.jobs.all[n].made < 0, "the land costs more than the first part of the fee");
        let first = h.jobs.rules.land.rent;
        days(&mut h, &mut here, 3 * YEAR);
        let j = &h.jobs.all[n];
        if j.step == Step::Open && !j.yours {
            assert_eq!(j.rent, (land as f64 * first).round() as i64);
        }
        days(&mut h, &mut here, 34 * YEAR);
        let j = &h.jobs.all[n];
        assert!(j.yours && j.runs() && j.made > land, "seed {seed}: {j:?}");
        yours += (j.step == Step::Open) as u32;
        assert!(h.job_price(&here, n as u32).unwrap() > land);
    }
    assert!(yours > 4, "most of them are let");
}

#[test]
fn the_odds_on_the_card_are_how_jobs_turn_out() {
    // Each contract is played to its end in many games, and the card is asked before each.
    for contract in Contract::ALL {
        let all: Vec<(f64, f64, bool)> = (0..40u64).into_par_iter().map(|seed| {
            let (mut h, mut here, n) = signed(contract, 500 + seed);
            let o = h.jobs.all[n as usize].offer.clone();
            let odds = h.job_odds(&here, &o, contract);
            while h.jobs.all[n as usize].step == Step::Building {
                days(&mut h, &mut here, 1);
            }
            let j = &h.jobs.all[n as usize];
            (odds.late as f64 / 100.0, odds.closed as f64 / 100.0, j.opened.is_some_and(|d| d > j.promised))
        }).collect();
        let said = all.iter().map(|a| a.0).sum::<f64>() / all.len() as f64;
        let was = all.iter().filter(|a| a.2).count() as f64 / all.len() as f64;
        assert!((said - was).abs() < 0.2, "{contract:?}: {said} said, {was} came");
        assert!(all.iter().all(|a| a.1 < 0.3));
    }
}

/// Leland with forty made-up lots, because the real lists may not be shared.
fn with_lots(seed: u64) -> (Holding, Village) {
    let data = CityData::named("leland-nc").unwrap();
    // Small enough for somebody who has not built anything yet.
    let ring = vec![[0.0, 9.0], [62.0, 9.0], [62.0, 79.0], [0.0, 79.0]];
    let streets = vec![("Test St".to_owned(), vec![[-200.0, 0.0], [200.0, 0.0]])];
    let lots = || (1..=40).map(|key| Lot { id: format!("made up {key}"), key, used_for: LotUse::Shops, hectares: 0.434, at: data.zones[0].at, zone: data.zone_at(data.zones[0].at), ring: ring.clone(), streets: streets.clone(), taken: None }).collect::<Vec<_>>();
    let (mut h, here) = begin(seed, &[]);
    h.open(&here, "leland-nc", lots);
    (h, here)
}

/// Who takes a lot takes away what is asked for on it. No company turns to another lot, or comes back smaller.
#[test]
fn taking_a_lot_only_takes_offers_away() {
    let mut gone = 0;
    for seed in 0..6 {
        let ((mut h, mut here), (mut other, mut there)) = (with_lots(seed), with_lots(seed));
        for _ in 0..36 {
            days(&mut h, &mut here, MONTH);
            days(&mut other, &mut there, MONTH);
            let all = other.job_offers(&there, "leland-nc");
            for o in h.job_offers(&here, "leland-nc") {
                assert!(all.contains(&o), "seed {seed}: {o:?}");
                let _ = h.sign(&mut here, &o, Contract::Manage);
            }
            let left = h.job_offers(&here, "leland-nc");
            assert!(left.iter().all(|o| all.contains(o)), "seed {seed}: {left:?}");
            gone += all.len() - left.len();
        }
    }
    assert!(gone > 5, "{gone}");
}

#[test]
fn a_lot_is_built_on_by_one_company_only() {
    let found = (0..20).find_map(|seed| {
        let (mut h, mut here) = with_lots(seed);
        (0..24).find_map(|_| {
            days(&mut h, &mut here, MONTH);
            h.job_offers(&here, "leland-nc").into_iter().find(|o| o.lot.is_some() && h.can_sign(&here, o, Contract::Manage).is_ok())
        }).map(|o| (h, here, o))
    });
    let (mut h, mut here, o) = found.expect("somebody wants one of the lots");
    h.sign(&mut here, &o, Contract::Manage).unwrap();
    let id = o.lot.clone().unwrap();
    let lot = h.city_named("leland-nc").unwrap().lots.iter().find(|l| l.id == id).unwrap().clone();
    assert!(lot.taken.is_some() && h.on_lot_in("leland-nc", &here, &lot).is_err());
    days(&mut h, &mut here, 10 * YEAR);
    assert!(h.job_offers(&here, "leland-nc").iter().all(|other| other.lot.as_ref() != Some(&id)));
}
