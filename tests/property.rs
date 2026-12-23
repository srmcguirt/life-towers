//! The player's side of the game: buying, improving, borrowing and losing property.

use life_towers::{ActionError, Fit, Owner, Sector, SimConfig, TowerWorld, cents};

fn city(change: impl FnOnce(&mut SimConfig)) -> TowerWorld {
    let mut cfg = SimConfig::default();
    cfg.property.player_initial = 5.0e6;
    cfg.property.larger_offices = 0.0;
    change(&mut cfg);
    TowerWorld::new(cfg)
}

fn check(w: &TowerWorld, what: &str) {
    assert_eq!(w.ledger.imbalance(w.firm_cash_total()), 0, "money leaked after {what}");
    w.check_invariants().unwrap_or_else(|v| panic!("after {what}: {v:?}"));
}

#[test]
fn every_deal_and_every_kind_of_work_balances_the_books() {
    let mut w = city(|c| c.birth.founding_rate = 0.0);
    let slot = 2;
    let a = slot * w.suites_per_floor;
    assert_eq!(w.fit_out(a, Fit::For(Sector::TechStartup)), Err(ActionError::NotYours));
    assert_eq!(w.borrow(cents(1.0)).is_ok(), false, "nothing to secure a loan on yet");

    let cash = w.ledger.player;
    let price = w.buy_floor(slot).unwrap();
    assert_eq!(w.ledger.player, cash - price);
    assert_eq!(w.owner_of(a), Owner::Player);
    assert_eq!(w.buy_floor(slot), Err(ActionError::AlreadyYours));
    check(&w, "buying");

    let room = w.credit_left();
    assert!(room > 0);
    assert!(w.borrow(room + 100).is_err());
    w.borrow(room).unwrap();
    check(&w, "borrowing");
    let worth = w.net_worth();
    w.repay(room / 2);
    assert_eq!(w.net_worth(), worth, "paying a debt does not change what you are worth");
    check(&w, "repaying");

    w.combine(a).unwrap();
    assert_eq!((w.bays_of(a), w.anchor_of(a + 1), w.room(a)), (2, a, 2 * w.cfg.firm.suite_max_heads));
    assert_eq!(w.combine(a), Err(ActionError::UnderWorks));
    check(&w, "combining");
    w.run(w.cfg.property.wall_days as u64);
    w.fit_out(a + 1, Fit::For(Sector::TechStartup)).unwrap();
    assert_eq!(w.property.fit[a], Fit::For(Sector::TechStartup), "the whole office is fitted out");
    w.run(w.cfg.property.fit_days as u64);
    w.renovate(a).unwrap();
    w.run(w.cfg.property.renovate_days as u64);
    assert!(w.property.condition[a] > 0.98);
    w.split(a).unwrap();
    assert_eq!((w.bays_of(a), w.bays_of(a + 1)), (1, 1));
    check(&w, "works");
    w.set_ask(a, 1.5).unwrap();
    assert!((w.rent_at(a) / w.market_rent(a) - 1.5).abs() < 1e-5);

    w.sell_floor(slot).unwrap();
    assert_eq!(w.owner_of(a), Owner::Market);
    check(&w, "selling");
}

#[test]
fn the_right_space_suits_a_tenant_and_the_wrong_space_does_not() {
    let mut w = city(|c| c.birth.founding_rate = 0.0);
    w.sandbox = true;
    let (slot, tech, cafe) = (2, Sector::TechStartup.idx(), Sector::AmenityCafe.idx());
    let a = slot * w.suites_per_floor;
    w.buy_floor(slot).unwrap();
    let plain = (w.suitability(a, tech), w.suitability(a, cafe));
    w.combine(a).unwrap();
    w.fit_out(a, Fit::For(Sector::TechStartup)).unwrap();
    w.renovate(a).unwrap();
    assert!(w.suitability(a, tech) > 1.2 * plain.0);
    assert!(w.suitability(a, cafe) < plain.1);
    assert!(w.market_rent(a) > w.market_rent(a + 2), "better space commands more rent");
}

/// The same three floors in the same cities, with and without the work.
#[test]
fn developing_floors_for_their_market_beats_leaving_them_alone() {
    let play = |develop: bool| -> i64 {
        (0..8)
            .map(|seed| {
                let mut w = city(|c| c.world.seed = 100 + seed);
                w.run(900);
                w.letting_agent = true;
                let slots = [w.floors + 1, w.floors + 2, w.floors + 3];
                for slot in slots {
                    w.buy_floor(slot).unwrap();
                }
                let bays = w.suites_per_floor;
                for day in 0..8 * 365 {
                    if develop && day % 30 == 0 && day < 6 * 365 {
                        for v in slots.into_iter().flat_map(|s| s * bays..(s + 1) * bays) {
                            if w.lettable(v) && w.bays_of(v) < 2 {
                                let _ = w.combine(v);
                            } else if w.lettable(v) && w.property.fit[v] == Fit::Shell {
                                let _ = w.fit_out(v, Fit::For(Sector::TechStartup));
                            }
                        }
                    }
                    w.step();
                }
                check(&w, "eight years");
                w.net_worth()
            })
            .sum()
    };
    let (idle, developed) = (play(false), play(true));
    println!("net worth: left alone {}, developed {}", idle / 800, developed / 800);
    assert!(developed > idle);
}

#[test]
fn running_out_of_cash_costs_you_your_floors() {
    let mut w = city(|c| {
        c.birth.founding_rate = 0.0;
        c.property.loan_rate = 0.12;
    });
    for slot in 0..4 {
        w.buy_floor(slot).unwrap();
    }
    w.borrow(w.credit_left()).unwrap();
    // Spend everything outside the city.
    w.ledger.external_out += w.ledger.player;
    w.ledger.player = 0;
    let mut lost = 0;
    for _ in 0..400 {
        w.step();
        lost += w.stats.floors_foreclosed;
        check(&w, "a day in debt");
    }
    assert!(lost > 0, "the bank should have sold something");
    assert!(w.ledger.player >= 0);
}

#[test]
fn a_settled_city_starts_the_calendar_with_tenants_in_place() {
    let w = TowerWorld::settled(SimConfig::default(), 600);
    assert_eq!((w.tick, w.date().to_string().as_str()), (0, "1 Jan 1990"));
    assert!(w.stats.total_firms() > 40);
    check(&w, "settling");
}

/// Watching people come and go must not change what happens to the city.
#[test]
fn watching_changes_nothing() {
    let run = |watch: bool| {
        let mut w = TowerWorld::new(SimConfig::default());
        let mut crowd = Vec::new();
        for _ in 0..300 {
            if watch {
                for hour in 7..19 {
                    life_towers::people::people_at(&w, hour as f32 * 60.0, &mut crowd);
                }
            }
            w.step();
        }
        (w.grid.clone(), w.pop.cash_reserve.clone(), w.ledger.external_in)
    };
    assert_eq!(run(true), run(false));
}
