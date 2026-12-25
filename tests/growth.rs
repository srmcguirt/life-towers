//! Starting small: the player's record, what investors ask for it, and people who look after places.

use life_towers::city::{Lot, LotUse};
use life_towers::site::venture::Refusal;
use life_towers::site::{Account, Holding, Plan, Site, Stage, Village, Who, usd};

/// Do the obvious thing in every project, then let a day pass.
fn day(h: &mut Holding, here: &mut Village) {
    let back = here.number;
    for number in 0..h.projects(here).len() as u32 {
        h.go(here, number);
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
    h.go(here, back);
    h.step(here);
    assert_eq!(h.imbalance(here), 0);
}

fn until(h: &mut Holding, here: &mut Village, years: u32, there: impl Fn(&Holding, &Village) -> bool) {
    for _ in 0..years * 365 {
        if there(h, here) {
            return;
        }
        day(h, here);
    }
    panic!("not within {years} years: {:?} {:?}", here.venture.stage, here.venture.news.last());
}

fn school(h: &Holding, here: &Village) -> Site {
    h.offers(here).into_iter().find(|s| s.id == "deep-creek").expect("the school is for sale")
}

/// A made-up lot with room for one building of shops, because the real list may not be shared.
fn lot(k: usize) -> Lot {
    let site = Site::deep_creek();
    let data = life_towers::city::CityData::named(&site.city).unwrap();
    let at = data.local(site.at);
    let ring = vec![[0.0, 9.0], [60.0, 9.0], [60.0, 69.0], [0.0, 69.0]];
    Lot { id: format!("made up {k}"), key: 3, used_for: LotUse::Shops, hectares: 0.36, at, zone: data.zone_at(at), ring, streets: vec![("Test St".into(), vec![[-200.0, 0.0], [200.0, 0.0]])], taken: None }
}

/// The corner lot and three more places like it, all of them open.
fn four(seed: u64) -> (Holding, Village) {
    let (mut h, mut here) = Holding::begin(Site::corner_lot(), seed);
    h.list_lots(&here, (0..3).map(lot).collect());
    for k in 0..3 {
        let site = h.on_lot(&here, &lot(k)).unwrap();
        h.start(&mut here, site).unwrap();
        here.venture.revise(Plan::first(here.venture.site)).unwrap();
    }
    until(&mut h, &mut here, 8, |h, here| h.projects(here).iter().all(|v| v.venture.stage == Stage::Open));
    day(&mut h, &mut here);
    (h, here)
}

#[test]
fn a_small_start_leads_to_the_old_school() {
    let (mut h, mut here) = Holding::begin(Site::corner_lot(), 3);
    let cash = usd(Site::corner_lot().player.cash);
    assert_eq!(here.venture.balance(Account::Holding), cash);
    // Too big for now, and nothing happens to those who try.
    let site = school(&h, &here);
    let (first, need) = (h.asks(&here, &site), h.your_part(&here, &site));
    assert_eq!(h.can_start(&here, &site), Err(Refusal::Unproven { need, have: cash }));
    assert_eq!(h.start(&mut here, site), Err(Refusal::Unproven { need, have: cash }));
    assert_eq!((h.projects(&here).len(), h.imbalance(&here)), (1, 0));

    // A finished place and partners who trust the player bring it within reach.
    until(&mut h, &mut here, 4, |_, here| here.venture.stage == Stage::Open);
    assert_eq!((h.record(&here, here.venture.site).opened, h.record(&here, here.venture.site).paid), (1, 0));
    until(&mut h, &mut here, 4, |_, here| here.venture.proven());
    let r = h.record(&here, here.venture.site);
    assert_eq!((r.opened, r.paid, r.lost, r.points), (1, 1, 0, 2 + r.partners as i32));
    here.venture.partners.trust = [70.0; 5];
    let site = school(&h, &here);
    assert_eq!(h.record(&here, &site).partners, 5);
    let (now, need) = (h.asks(&here, &site), h.your_part(&here, &site));
    assert!(now < first / 3.0 && need < cash, "{now} {need}");
    h.start(&mut here, site).unwrap();
    assert_eq!((here.venture.site.id.as_str(), here.venture.asked), ("deep-creek", now));
    // Work before the loan is the player's alone, and so it is part of what they have to bring.
    let p = &here.venture.site.pursuit;
    assert!(need >= usd(p.bid + p.diligence + p.rezoning));
}

#[test]
fn trust_stays_in_the_city_where_it_was_earned() {
    let (mut h, mut here) = Holding::begin(Site::corner_lot(), 3);
    until(&mut h, &mut here, 8, |_, here| here.venture.proven());
    here.venture.partners.trust = [90.0; 5];
    let there = Site { id: "elsewhere".into(), city: "elsewhere".into(), ..Site::deep_creek().clone() };
    let (a, b) = (h.record(&here, Site::deep_creek()), h.record(&here, &there));
    assert_eq!((a.partners, b.partners), (5, 0));
    assert_eq!((a.opened, a.paid), (b.opened, b.paid), "finished places count everywhere");
    assert!(h.asks(&here, Site::deep_creek()) < h.asks(&here, &there));
}

#[test]
fn a_lost_place_costs_what_a_finished_one_earned() {
    let (mut h, mut here) = four(3);
    let before = h.record(&here, here.venture.site);
    h.go(&mut here, 0);
    here.venture.trouble = Some(life_towers::site::venture::Trouble { since: here.venture.day, until: here.venture.day, loan_due: true });
    here.give_up().unwrap();
    let after = h.record(&here, here.venture.site);
    assert_eq!((after.lost, after.opened), (1, before.opened - 1));
    assert!(after.points <= before.points - 3, "{before:?} {after:?}");
}

#[test]
fn a_player_who_brings_more_owns_more() {
    let owned = |bring: f64| {
        let (mut h, mut here) = Holding::begin(Site::corner_lot(), 5);
        here.venture.bring(bring).unwrap();
        until(&mut h, &mut here, 4, |_, here| here.venture.stage == Stage::Open);
        assert_eq!(here.venture.bring(0.5), Err(Refusal::NotNow));
        here.venture.owned()
    };
    // Investors never take less than they ask for.
    let ask = Site::corner_lot().player.asks(0);
    assert!((owned(0.0) - ask).abs() < 0.01 && (owned(0.05) - ask).abs() < 0.01);
    assert!((owned(0.4) - 0.4).abs() < 0.01);
}

#[test]
fn what_investors_ask_is_settled_with_the_loan() {
    let (mut h, mut here) = Holding::begin(Site::corner_lot(), 5);
    let ask = here.venture.asked;
    here.venture.partners.trust = [90.0; 5];
    day(&mut h, &mut here);
    let better = here.venture.asked;
    assert!(better < ask, "a better record helps projects that are still being planned");
    until(&mut h, &mut here, 4, |_, here| here.venture.stage == Stage::Building);
    let part = here.venture.share();
    here.venture.partners.trust = [10.0; 5];
    day(&mut h, &mut here);
    assert_eq!(here.venture.share(), part);
}

#[test]
fn nobody_has_time_for_four_places() {
    let (mut h, mut here) = four(3);
    assert_eq!(h.yours(&here), 4);
    let waste: Vec<f64> = h.projects(&here).iter().map(|v| v.venture.wasted()).collect();
    assert!(waste.iter().all(|w| *w > 0.0 && *w == waste[0]), "{waste:?}");
    // Two managers later there is enough time for the other two.
    for number in 0..2 {
        h.go(&mut here, number);
        here.hire(Some(number as usize)).unwrap();
        assert!(here.venture.manager_fee() > here.venture.site.player.management_fee);
    }
    day(&mut h, &mut here);
    assert_eq!(h.yours(&here), 2);
    assert!(h.projects(&here).iter().all(|v| v.venture.wasted() == 0.0));
    // Whoever does the work gets the fee.
    let paid = |h: &Holding, here: &Village| h.projects(here).iter().map(|v| v.venture.balance(Account::Bills)).collect::<Vec<_>>();
    let before = paid(&h, &here);
    for _ in 0..60 {
        day(&mut h, &mut here);
    }
    assert!(paid(&h, &here).iter().zip(before).all(|(a, b)| *a > b));
    // Letting a manager go gives the player the work back.
    h.go(&mut here, 0);
    here.hire(None).unwrap();
    day(&mut h, &mut here);
    assert!(here.venture.wasted() > 0.0);
}

#[test]
fn there_is_nothing_to_look_after_before_opening_day() {
    let (mut h, mut here) = Holding::begin(Site::corner_lot(), 3);
    assert_eq!(here.hire(Some(0)), Err(Refusal::NotNow));
    until(&mut h, &mut here, 4, |_, here| here.venture.stage == Stage::Open);
    assert_eq!(here.hire(Some(99)), Err(Refusal::NotNow));
    here.hire(Some(0)).unwrap();
}

#[test]
fn a_manager_keeps_the_players_promises() {
    let (mut h, mut here) = Holding::begin(Site::corner_lot(), 3);
    until(&mut h, &mut here, 4, |_, here| here.venture.stage == Stage::Open);
    here.world.letting_agent = false;
    here.hire(Some(1)).unwrap();
    assert!(here.world.letting_agent, "they pick the tenants too");
    for who in [Who::Center, Who::College, Who::Street] {
        here.venture.make_promise(who).unwrap();
    }
    for _ in 0..3 * 365 {
        day(&mut h, &mut here);
        assert_eq!(here.waiting(), 0, "nobody waits for the player");
    }
    let last = here.venture.partners.last;
    assert_eq!([Who::Center, Who::College, Who::Street].map(|w| last[w as usize]), [Some(true); 3], "{:?}", here.venture.news);
}

#[test]
fn which_place_is_on_screen_changes_nothing_for_managers_and_investors() {
    let run = |peek: bool| {
        let (mut h, mut here) = four(7);
        for number in 1..3 {
            h.go(&mut here, number);
            here.hire(Some(1)).unwrap();
            here.venture.make_promise(Who::Center).unwrap();
        }
        h.go(&mut here, 0);
        for k in 0..2 * 365u32 {
            if peek && k % 11 == 0 {
                h.go(&mut here, k / 11 % 4);
            }
            day(&mut h, &mut here);
        }
        let cash = here.venture.balance(Account::Holding);
        (cash, h.record(&here, Site::corner_lot()), h.projects(&here).iter().map(|v| (v.venture.debt(), v.venture.you.received, v.venture.news.len(), v.venture.wasted())).collect::<Vec<_>>())
    };
    assert_eq!(run(false), run(true));
}
