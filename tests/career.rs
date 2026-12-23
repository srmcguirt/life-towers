//! Several cities, one bank account.

use life_towers::career::{Career, kinds, typical};
use life_towers::{SimConfig, TowerWorld, credits};

fn open_next(career: &mut Career, world: &mut TowerWorld) {
    let place = career.openings()[0].clone();
    let new = place.arrive(&world.cfg, career.seed, world.tick, 0);
    career.open(world, place, new);
}

#[test]
fn every_kind_of_place_is_bigger_and_dearer_than_the_last() {
    for pair in kinds().windows(2) {
        assert!(pair[1].standing() > pair[0].standing() && pair[1].floors > pair[0].floors);
        assert!(pair[1].rent > pair[0].rent && pair[1].goal > pair[0].goal);
        assert!(pair[0].goal > pair[1].stake, "you arrive with enough to start on");
    }
}

/// The third kind is the calibrated city, but for its two strong trades.
#[test]
fn the_calibrated_city_stays_calibrated() {
    let (mut c, usual) = (typical(2, 9), SimConfig::default());
    let total = |c: &SimConfig| c.sectors.external_demand.iter().sum::<f32>();
    assert!((total(&c) / total(&usual) - 1.0).abs() < 1e-3);
    c.world = usual.world.clone();
    c.macro_cycle.seed = None;
    c.sectors.external_demand = usual.sectors.external_demand;
    assert_eq!(c.to_toml(), usual.to_toml());
}

#[test]
fn the_stake_buys_a_floor_wherever_a_career_starts() {
    for rung in 0..kinds().len() {
        for seed in 0..12 {
            let (_, w) = Career::begin(&SimConfig::default(), 31 * seed + 2, rung);
            let cheapest = (0..w.floor_built.len()).filter(|&s| w.floor_built[s] > 0).map(|s| w.buy_price(s)).min().unwrap();
            assert!(cheapest <= w.ledger.player, "seed {seed}, {}: {} for a floor", kinds()[rung].name, credits(cheapest));
        }
    }
}

#[test]
fn cities_share_the_money_the_calendar_and_the_economy() {
    let (mut career, mut w) = Career::begin(&SimConfig::default(), 77, 0);
    w.wire(2_000_000_00);
    w.buy_floor(0).unwrap();
    w.borrow(20_000_00).unwrap();
    for _ in 0..2_000 {
        w.step();
    }
    assert!(career.climb(&w) && !career.openings().is_empty());
    let (worth, day, old_economy) = (career.worth(&w), w.tick, w.cycle.economy);
    open_next(&mut career, &mut w);
    assert_eq!((career.worth(&w), w.tick), (worth, day));
    assert_eq!(w.cycle.economy, old_economy);
    let slot = 1;
    w.buy_floor(slot).unwrap();
    for _ in 0..400 {
        w.step();
        career.step_away(&mut w);
        let away = &career.away[0].world;
        assert_eq!((away.ledger.player, away.tick), (0, w.tick));
        assert_eq!(away.cycle.economy, w.cycle.economy);
        w.check_invariants().unwrap();
        away.check_invariants().unwrap();
    }
    // Rent from the first town reaches the account here.
    assert!(career.away[0].world.ledger.external_out > 0);
    career.travel(&mut w, 0);
    assert_eq!(career.here.rung, 0);
    assert!(w.is_mine(0) && w.ledger.loan == 20_000_00 && !w.letting_agent);
    assert!(career.away[0].world.is_mine(slot * career.away[0].world.suites_per_floor));
}

/// Bills in one city can be paid with money made in another, and if there is none left the
/// bank steps in there.
#[test]
fn the_bank_takes_floors_in_cities_far_away_too() {
    let (mut career, mut w) = Career::begin(&SimConfig::default(), 78, 0);
    w.wire(1_000_000_00);
    w.buy_floor(0).unwrap();
    career.climb(&w);
    open_next(&mut career, &mut w);
    w.wire(-w.ledger.player);
    career.away[0].world.cfg.finance.maintenance_per_suite = 5_000.0;
    let mut lost = false;
    for _ in 0..40 {
        w.step();
        lost |= !career.step_away(&mut w).is_empty();
        w.check_invariants().unwrap();
        career.away[0].world.check_invariants().unwrap();
    }
    assert!(lost && w.ledger.player >= 0);
    assert_eq!(career.away[0].world.portfolio().floors, 0);
}

#[test]
fn selling_up_brings_in_what_it_said_it_would() {
    let (_, mut w) = Career::begin(&SimConfig::default(), 79, 2);
    w.wire(3_000_000_00);
    for slot in [0, 1, 26] {
        w.buy_floor(slot).unwrap();
    }
    w.borrow(200_000_00).unwrap();
    let office = (0..w.total_suites()).find(|&v| w.head_rent(v).is_ok()).unwrap();
    w.rent_office(office).unwrap();
    w.run(300);
    let promised = w.worth_if_sold();
    assert_eq!(w.sell_up(), promised);
    assert_eq!((w.ledger.loan, w.portfolio().floors, w.property.heads.len()), (0, 0, 0));
    w.check_invariants().unwrap();
    w.run(30);
}

/// The same seed is the same career, wherever the player goes in it.
#[test]
fn a_career_can_be_repeated() {
    let play = || {
        let (mut career, mut w) = Career::begin(&SimConfig::default(), 80, 0);
        w.wire(900_000_00);
        career.climb(&w);
        w.run(500);
        open_next(&mut career, &mut w);
        w.run(100);
        (career.here.name.clone(), w.pop.uid.clone(), w.ledger.clone())
    };
    assert_eq!(play(), play());
}
