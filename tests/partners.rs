//! Local partners: what they bring, the dates on promises, and what a broken one costs.

use life_towers::site::partners::NEUTRAL;
use life_towers::site::venture::{Refusal, ShopDay};
use life_towers::site::{Account, Deal, Holding, Plan, Site, Stage, Venture, Village, Who, usd};

/// A day of a player who does the obvious thing.
fn day(h: &mut Holding, here: &mut Village) {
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
    h.step(here);
    assert_eq!(h.imbalance(here), 0);
    assert_eq!(here.world.ledger.imbalance(here.world.firm_cash_total()), 0);
}

/// A village on its opening day, with promises to all of these made while it was being drawn.
fn opened(seed: u64, promises: &[Who]) -> (Holding, Village) {
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), seed);
    for _ in 0..12 * 365 {
        if here.venture.stage == Stage::Design {
            promises.iter().for_each(|&w| drop(here.venture.make_promise(w)));
        }
        day(&mut h, &mut here);
        if here.venture.stage == Stage::Open {
            return (h, here);
        }
    }
    panic!("never opened: {:?}", here.venture.news.last());
}

fn trust(v: &Village, who: Who) -> f64 {
    v.venture.partners.trust[who as usize]
}

#[test]
fn the_clock_starts_on_opening_day() {
    let (mut h, mut here) = opened(3, &[Who::Center]);
    let v = &here.venture;
    assert_eq!(v.promise(Who::Center).unwrap().due, Some(v.day + v.time_for(Who::Center)));
    assert_eq!(here.venture.make_promise(Who::Center), Err(Refusal::Already));
    // A promise made later counts from that day.
    day(&mut h, &mut here);
    here.venture.make_promise(Who::Street).unwrap();
    assert_eq!(here.venture.promise(Who::Street).unwrap().due, Some(here.venture.day + here.venture.time_for(Who::Street)));
}

#[test]
fn the_city_wants_its_grant_back_without_the_jobs() {
    let mut v = Venture::new(Site::deep_creek(), 3);
    let full = |v: &Venture| ShopDay { net: usd(2000.0), rent: usd(2000.0), let_bays: v.bays(), bays: v.bays() };
    let mut before = 0;
    for _ in 0..16 * 365 {
        match v.stage {
            Stage::Planning | Stage::Refused => drop(v.submit()),
            Stage::Ready => {
                drop(v.make_promise(Who::Office));
                before = v.balance(Account::City);
                drop(v.close_loan());
            }
            _ => {}
        }
        let feed = if v.opened.is_some() { full(&v) } else { ShopDay::default() };
        v.step(feed);
        assert_eq!(v.imbalance(), 0);
        if v.stage == Stage::Open && v.promise(Who::Office).is_none() {
            break;
        }
        if v.stage == Stage::Open {
            assert_eq!(v.balance(Account::City), before - v.partners.grant, "the grant has been paid");
            assert_eq!(v.grant_at_risk(), v.partners.grant, "nobody works here");
        }
    }
    assert_eq!(v.partners.last[Who::Office as usize], Some(false));
    assert_eq!(v.balance(Account::City), before, "all of it went back");
    assert_eq!(v.can_promise(Who::Office), Err(Refusal::Already), "one grant to a project");
}

#[test]
fn a_broken_promise_is_heard_all_over_the_city() {
    let (mut h, mut here) = opened(3, &[Who::Center]);
    let lot = h.offers(&here).remove(0);
    h.start(&mut here, lot).unwrap();
    h.go(&mut here, 0);
    let due = here.venture.promise(Who::Center).unwrap().due.unwrap();
    while here.venture.day <= due + 1 && here.venture.promise(Who::Center).is_some() {
        day(&mut h, &mut here);
        here.turn_down();
    }
    assert_eq!(here.venture.partners.last[Who::Center as usize], Some(false));
    assert!(trust(&here, Who::Center) < trust(&here, Who::Lender) && trust(&here, Who::Lender) < NEUTRAL);
    assert!(matches!(here.venture.can_promise(Who::Center), Err(Refusal::NotYet { .. })));
    assert!(here.venture.voice() < 0.0, "nobody speaks up for the project now");
    // Tenants have heard as well.
    assert!(here.venture.rent_lost() > 0.02 && here.venture.haste() < 0.95);
    (0..30).for_each(|_| day(&mut h, &mut here));
    let shop = here.shops()[0];
    let w = &here.world;
    assert!((w.office_rent(shop) as f64) < 0.98 * w.going_rent(shop) as f64 / 100.0, "they pay less than the going rent");
    for v in h.projects(&here) {
        assert_eq!(v.venture.partners.trust, here.venture.partners.trust, "every project in the city");
    }
}

#[test]
fn a_new_owner_can_get_a_starter_lease() {
    let (mut h, mut here) = opened(3, &[Who::Center, Who::Lender]);
    let mut done = 0;
    for _ in 0..3 * 365 {
        day(&mut h, &mut here);
        let Some(o) = here.owners.clone() else { continue };
        assert!((1..=3).contains(&o.people.len()) && here.world.lettable(o.shop), "the shop is kept for them");
        let a = &o.people[0];
        let offer = here.with_deal(a, Deal::Starter, false);
        assert!(offer.terms.rent < a.terms.rent && offer.savings_days > a.savings_days);
        assert!(here.take_in(a.uid, Deal::Starter, true).is_err(), "the lender wants a longer lease");
        let deal = if done == 0 { (Deal::Starter, false) } else { (Deal::Share, true) };
        let terms = here.with_deal(a, deal.0, deal.1).terms;
        here.take_in(a.uid, deal.0, deal.1).unwrap();
        assert_eq!(here.venture.imbalance(), 0);
        let i = here.world.firm_by_uid(a.uid).expect("they have moved in");
        assert_eq!(here.world.pop.lease[i].rent, terms.rent);
        let who = [Who::Center, Who::Lender][done];
        assert!(here.venture.promise(who).is_none_or(|p| p.done == 1));
        done += 1;
        if done == 2 {
            break;
        }
    }
    assert_eq!(done, 2);
    // Sales shares and repayments balance too.
    (0..200).for_each(|_| day(&mut h, &mut here));
}

#[test]
fn the_college_gets_a_shop_for_a_year() {
    let (mut h, mut here) = opened(3, &[Who::College]);
    (0..30).for_each(|_| day(&mut h, &mut here));
    here.hold_classes().unwrap();
    assert!(here.hold_classes().is_err());
    let shop = here.classroom().unwrap();
    for _ in 0..360 {
        day(&mut h, &mut here);
        assert!(here.world.business_at(shop).is_none() && !here.world.lettable(shop));
    }
    assert_eq!(here.venture.partners.last[Who::College as usize], Some(true));
    assert!(trust(&here, Who::College) > NEUTRAL);
    (0..10).for_each(|_| day(&mut h, &mut here));
    assert_eq!(here.classroom(), None);
}

#[test]
fn selling_early_breaks_what_is_not_done() {
    let (mut h, mut here) = opened(3, &[Who::Office, Who::Street]);
    for _ in 0..10 * 365 {
        if here.venture.sale_proceeds() >= 0 {
            break;
        }
        day(&mut h, &mut here);
    }
    // A new promise, so there is one to break.
    if here.venture.promise(Who::Lender).is_none() {
        here.venture.make_promise(Who::Lender).unwrap();
    }
    here.sell().unwrap();
    assert_eq!(here.venture.imbalance(), 0);
    assert!(here.venture.partners.promises.is_empty());
    assert_eq!(here.venture.partners.last[Who::Lender as usize], Some(false));
}

#[test]
fn main_street_leaves_when_chains_come_first() {
    let mut v = Venture::new(Site::deep_creek(), 3);
    assert_eq!((v.bad_name(), v.rent_lost(), v.haste()), (0.0, 0.0, 1.0), "nobody has heard of the player yet");
    v.make_promise(Who::Street).unwrap();
    assert!(v.voice() > 0.0);
    v.revise(Plan { local_first: false, ..v.plan }).unwrap();
    v.step(ShopDay::default());
    assert_eq!(v.partners.last[Who::Street as usize], Some(false));
    assert_eq!(v.can_promise(Who::Street), Err(Refusal::NotYet { days: v.site.partners.rest }));
}

#[test]
fn a_place_without_shops_has_no_partners() {
    let homes = Box::leak(Box::new(Site { shops: life_towers::site::plan::Shops { most: 0, ..Site::deep_creek().shops.clone() }, ..Site::deep_creek().clone() }));
    let v = Venture::new(homes, 3);
    assert!(Who::ALL.iter().all(|&w| v.can_promise(w) == Err(Refusal::NotNow)));
}
