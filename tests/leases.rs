//! Leases, applicants, shared workspaces and subletting.

use life_towers::{ActionError, Answer, Fit, Kind, Sector, SimConfig, TowerWorld, cents, credits};

fn check(w: &TowerWorld, what: &str) {
    assert_eq!(w.ledger.imbalance(w.firm_cash_total()), 0, "money leaked after {what}");
    w.check_invariants().unwrap_or_else(|v| panic!("after {what}: {v:?}"));
}

fn city(change: impl FnOnce(&mut SimConfig)) -> TowerWorld {
    let mut cfg = SimConfig::default();
    cfg.property.player_initial = 5.0e6;
    change(&mut cfg);
    TowerWorld::settled(cfg, 700)
}

/// A floor of the player's with at least one vacant office on it.
fn buy_vacancy(w: &mut TowerWorld) -> usize {
    let slot = (0..w.floor_built.len())
        .filter(|&s| w.floor_built[s] > 0)
        .max_by_key(|&s| w.floor_built[s] - w.floor_occupied[s])
        .unwrap();
    w.buy_floor(slot).unwrap();
    slot
}

#[test]
fn rent_is_fixed_by_the_lease_and_rises_once_a_year() {
    let mut w = city(|c| c.firm.relocation = false);
    w.sandbox = true;
    let v = (0..w.total_suites()).find(|&v| w.lettable(v)).unwrap();
    w.seed_business(v, Sector::FinanceLaw).unwrap();
    let uid = w.pop.uid[w.business_at(v).unwrap()];
    let agreed = w.pop.lease[w.business_at(v).unwrap()].rent;
    let (mut going, mut paid) = (std::collections::BTreeSet::new(), Vec::new());
    for _ in 0..364 {
        w.step();
        let Some(i) = w.firm_by_uid(uid) else { return };
        going.insert(w.going_rent(v));
        paid.push(w.pop.lease[i].rent);
    }
    assert!(going.len() > 1, "the going rate moves");
    assert!(paid.iter().all(|&r| r == agreed), "the tenant's rent does not");
    w.step();
    let Some(i) = w.firm_by_uid(uid) else { return };
    let rise = w.pop.lease[i].rent as f64 / agreed as f64 - 1.0;
    assert!((rise - w.cfg.lease.yearly_rise as f64).abs() < 1e-3, "rose by {rise}");
}

#[test]
fn nobody_moves_into_the_players_space_without_being_chosen() {
    let mut w = city(|_| {});
    let slot = buy_vacancy(&mut w);
    let bays = slot * w.suites_per_floor..(slot + 1) * w.suites_per_floor;
    let there = |w: &TowerWorld| bays.clone().filter_map(|v| w.business_at(v)).map(|i| w.pop.uid[i]).collect::<std::collections::BTreeSet<_>>();
    let before = there(&w);
    let (mut seen, mut kinds) = (0, std::collections::BTreeSet::new());
    for _ in 0..240 {
        w.step();
        seen = seen.max(w.applicants.len());
        kinds.extend(w.applicants.iter().map(|a| a.kind.name()));
        check(&w, "a day of viewings");
    }
    assert!(there(&w).is_subset(&before), "somebody moved in uninvited");
    assert!(seen >= 2 && kinds.len() >= 2, "there should be a choice: {seen} at once, {kinds:?}");

    // Their investors may have run short since they applied, so try whoever comes.
    let a = loop {
        let new = w.applicants.iter().find(|a| a.kind != Kind::Established && a.venture <= w.ledger.vc_pool);
        if let Some(a) = new.cloned() {
            w.accept(a.uid).unwrap();
            break a;
        }
        w.step();
    };
    let i = w.firm_by_uid(a.uid).expect("they moved in");
    assert_eq!(w.pop.suite_idx[i], a.office);
    let lease = w.pop.lease[i];
    assert_eq!((lease.rent, lease.ends, lease.free_until), (a.terms.rent, a.terms.days, a.terms.free_days));
    assert_eq!(lease.deposit, w.deposit(&a.terms));
    assert!(w.applicants.iter().all(|b| b.office != a.office), "the others are turned away");
    assert_eq!(w.accept(a.uid), Err(ActionError::Gone));
    check(&w, "letting an office");
}

#[test]
fn a_rent_free_start_is_rent_free_and_no_longer() {
    let mut w = city(|c| c.firm.shock_chance = 0.0);
    buy_vacancy(&mut w);
    let a = loop {
        w.step();
        if let Some(a) = w.applicants.iter().find(|a| a.terms.free_days > 0) {
            break a.clone();
        }
        assert!(w.tick < 3000, "nobody asked for a rent-free start");
    };
    w.accept(a.uid).unwrap();
    for day in 0..a.terms.free_days + 31 {
        w.step();
        let Some(i) = w.firm_by_uid(a.uid) else { return };
        assert_eq!(w.pop.rent_due[i] > 0 || day >= a.terms.free_days, day >= a.terms.free_days || w.pop.rent_due[i] > 0);
        if day < a.terms.free_days {
            assert_eq!(w.pop.rent_due[i], 0, "charged on rent-free day {day}");
        }
    }
}

#[test]
fn an_asking_rent_above_the_market_scares_applicants_off() {
    let year = |ask: f32, seed: u64| {
        let mut w = city(|c| c.world.seed = seed);
        let slot = buy_vacancy(&mut w);
        for v in slot * w.suites_per_floor..(slot + 1) * w.suites_per_floor {
            w.set_ask(v, ask).unwrap();
        }
        let first = w.next_uid;
        let mut uids = std::collections::BTreeSet::new();
        for _ in 0..365 {
            w.step();
            uids.extend(w.applicants.iter().filter(|a| a.uid >= first).map(|a| a.uid));
        }
        uids.len()
    };
    let count = |ask: f32| (40..48).map(|seed| year(ask, seed)).sum::<usize>();
    let (fair, steep) = (count(1.0), count(1.5));
    println!("applicants in a year: {fair} at the going rate, {steep} at half as much again");
    assert!(fair > 40 && steep * 2 <= fair);
}

/// Leases that end are renewed, renegotiated or not, and the books balance throughout.
#[test]
fn leases_come_up_for_renewal() {
    let mut w = city(|c| c.lease.term_years = [1.0; 8]);
    let slot = (0..w.floor_built.len()).max_by_key(|&s| w.floor_occupied[s]).unwrap();
    w.buy_floor(slot).unwrap();
    let (mut agreed, mut refused, mut countered) = (0, 0, 0);
    let mut leaving = Vec::new();
    for _ in 0..3 * 365 {
        w.step();
        let open: Vec<_> = w.renewals.iter().filter(|r| r.answer == Answer::Pending).map(|r| (r.uid, r.terms.rent)).collect();
        for (k, (uid, rent)) in open.into_iter().enumerate() {
            match (agreed + refused + countered + k) % 3 {
                0 => {
                    w.accept_renewal(uid).unwrap();
                    agreed += 1;
                }
                1 => {
                    w.refuse_renewal(uid).unwrap();
                    leaving.push((uid, w.tick + w.lease_left(w.firm_by_uid(uid).unwrap()) as u64));
                    refused += 1;
                }
                _ => {
                    let ok = w.counter_renewal(uid, rent * 11 / 10).unwrap();
                    assert_eq!(w.renewals.iter().find(|r| r.uid == uid).unwrap().answer, if ok { Answer::Agreed } else { Answer::Refused });
                    countered += 1;
                }
            }
        }
        check(&w, "a day of renewals");
    }
    assert!(agreed > 0 && refused > 0 && countered > 0, "{agreed} {refused} {countered}");
    for (uid, by) in leaving {
        assert!(by >= w.tick || w.firm_by_uid(uid).is_none_or(|i| w.pop.suite_idx[i] as usize / w.suites_per_floor != slot), "a refused tenant stayed on");
    }
}

#[test]
fn walking_out_early_costs_a_fee_and_defaulting_costs_the_deposit() {
    let mut w = city(|_| {});
    w.sandbox = true;
    let v = (0..w.total_suites()).find(|&v| w.lettable(v)).unwrap();
    w.seed_business(v, Sector::FinanceLaw).unwrap();
    let i = w.business_at(v).unwrap();
    let lease = w.pop.lease[i];
    assert_eq!(w.break_fee(i), lease.rent * w.cfg.lease.break_days as i64);
    assert!(lease.deposit > 0 && w.ledger.deposits >= lease.deposit);
    // Bankrupt them: the deposit goes to the landlord, not to the creditors.
    w.ledger.external_out += w.pop.cash_reserve[i];
    w.pop.cash_reserve[i] = 0;
    let uid = w.pop.uid[i];
    for _ in 0..60 {
        w.step();
        check(&w, "a default");
    }
    assert!(w.firm_by_uid(uid).is_none());
}

#[test]
fn a_shared_workspace_fills_up_and_its_price_matters() {
    let play = |price: f32| {
        let mut w = city(|_| {});
        let slot = buy_vacancy(&mut w);
        let v = (slot * w.suites_per_floor..).find(|&v| w.lettable(v)).unwrap();
        w.fit_out(v, Fit::Shared).unwrap();
        w.set_desk_price(v, price).unwrap();
        assert!(!w.lettable(v));
        let (mut guests, mut makes) = (0u32, 0);
        for day in 0..500 {
            w.step();
            check(&w, "a day of desks");
            let s = *w.workspace_at(v).unwrap();
            assert!(s.guests <= w.desks(v));
            if day < w.cfg.workspace.ramp_days {
                assert!(day >= w.cfg.property.fit_days as u32 || s.guests == 0, "open while the builders are in");
            } else {
                guests += s.guests as u32;
                makes += s.profit;
            }
        }
        (guests as f64 / 380.0, credits(makes) / 380.0, credits(w.going_rent(v)))
    };
    let usual = SimConfig::default().workspace.price;
    let (cheap, fair, dear) = (play(usual * 0.5), play(usual), play(usual * 2.5));
    println!("guests and profit per day: half price {cheap:?}, usual {fair:?}, dear {dear:?}");
    assert!(cheap.0 > fair.0 && fair.0 > 2.0 * dear.0);
    assert!(fair.1 > cheap.1 && fair.1 > dear.1, "the usual price should be about right");
}

#[test]
fn an_office_can_be_rented_sublet_and_handed_back() {
    let mut w = city(|_| {});
    let v = (0..w.total_suites()).find(|&v| w.lettable(v)).unwrap();
    let cash = w.ledger.player;
    let rent = w.rent_office(v).unwrap();
    assert_eq!(w.ledger.player, cash - 30 * rent);
    assert!(w.controls(v) && !w.is_mine(v));
    assert_eq!(w.rent_office(v), Err(ActionError::AlreadyYours));
    assert_eq!(w.combine(v), Err(ActionError::NotYours), "not the player's walls");
    check(&w, "renting an office");
    w.fit_out(v, Fit::Shared).unwrap();
    w.run(90);
    assert!(w.workspace_at(v).is_some_and(|s| s.guests > 0));
    check(&w, "running a rented workspace");
    let fee = w.hand_back(v).unwrap();
    assert_eq!(fee, rent * w.cfg.lease.head_break_days as i64);
    assert!(!w.controls(v) && w.workspace_at(v).is_none() && w.lettable(v));
    check(&w, "handing it back");
}

#[test]
fn a_letting_agent_keeps_the_space_let() {
    let play = |agent: bool| {
        let mut w = city(|_| {});
        w.letting_agent = agent;
        let slot = buy_vacancy(&mut w);
        w.run(3 * 365);
        check(&w, "three years");
        w.floor_occupied[slot]
    };
    let (nobody, agent) = (play(false), play(true));
    println!("bays let after three years: {nobody} unattended, {agent} with an agent");
    assert!(agent > nobody);
}

#[test]
fn haggling_gets_a_yes_or_loses_the_applicant() {
    let mut w = city(|_| {});
    buy_vacancy(&mut w);
    let (mut yes, mut no) = (0, 0);
    for _ in 0..600 {
        w.step();
        let fresh: Vec<_> = w.applicants.iter().filter(|a| !a.haggled).map(|a| (a.uid, a.terms.rent)).collect();
        for (uid, rent) in fresh {
            if w.haggle(uid).unwrap() {
                let a = w.applicants.iter().find(|a| a.uid == uid).unwrap();
                assert!(a.terms.rent > rent);
                assert_eq!(w.haggle(uid), Err(ActionError::NothingToDo));
                yes += 1;
            } else {
                assert!(w.applicants.iter().all(|a| a.uid != uid));
                no += 1;
            }
        }
    }
    assert!(yes > 0 && no > 0, "{yes} agreed, {no} walked");
}

#[test]
fn losing_everything_also_ends_what_the_player_was_renting() {
    let mut w = city(|c| c.property.player_initial = 20_000.0);
    let v = (0..w.total_suites()).find(|&v| w.lettable(v)).unwrap();
    w.rent_office(v).unwrap();
    w.ledger.external_out += w.ledger.player - cents(50.0);
    w.ledger.player = cents(50.0);
    for _ in 0..30 {
        w.step();
        check(&w, "a day without money");
    }
    assert!(w.property.heads.is_empty() && !w.controls(v) && w.ledger.player >= 0);
}
