//! A saved game goes on as if it had never been put away, and games of older versions still open.

use life_towers::city::{CityData, Lot, LotUse};
use life_towers::site::saved::{self, Card};
use life_towers::site::{Deal, Holding, Plan, Site, Stage, Village, Who, Work};
use life_towers::{Answer, Fit, Sector};
use rayon::prelude::*;

fn card() -> Card {
    Card { company: "Oak & Sons".into(), place: "Deep Creek".into(), projects: 1, date: "1 Jan 2027".into(), stage: "Open".into(), open: true, building: false, homes: false, cash: 5, economy: "Normal".into(), bank: "No loan yet".into(), trouble: false }
}

fn text(h: &Holding, here: &Village) -> Vec<u8> {
    saved::write(&card(), here.venture.plan, h, here)
}

/// Look after every project, and leave out nothing that a game has to remember: promises, classes, new
/// owners who share their sales, later buildings, better shops, and tenants who come without an agent.
fn play(h: &mut Holding, here: &mut Village) {
    let back = here.number;
    for number in 0..h.projects(here).len() as u32 {
        h.go(here, number);
        let v = &mut here.venture;
        match v.stage {
            Stage::Planning | Stage::Refused => drop(v.submit()),
            Stage::Ready => drop(v.close_loan()),
            Stage::Open => {
                let _ = v.refinance();
                for who in Who::ALL {
                    let _ = v.make_promise(who);
                }
                let _ = v.add(v.plan.with_building(false));
            }
            _ => {}
        }
        if v.trouble.is_some() && v.ask_for_time().is_err() {
            let _ = v.rescue();
        }
        let day = v.day;
        let _ = here.hold_classes();
        if day % 90 == 0
            && let Some(empty) = here.shops().into_iter().find(|&s| here.world.lettable(s))
        {
            let _ = here.improve(empty, Work::Fit(Sector::AmenityCafe));
        }
        // Nobody is answered at once, so that somebody is often waiting.
        if let Some(o) = here.owners.as_ref().filter(|o| day + 5 > o.until) {
            let _ = here.take_in(o.people[0].uid, Deal::Share, true);
        }
        let w = &mut here.world;
        w.letting_agent = number != 0;
        if number == 0 {
            if let Some(uid) = w.applicants.iter().find(|a| a.waited > 9).map(|a| a.uid) {
                let _ = w.accept(uid);
            }
            if let Some(uid) = w.renewals.iter().find(|r| r.answer == Answer::Pending).map(|r| r.uid) {
                let _ = w.accept_renewal(uid);
            }
        }
    }
    h.go(here, back);
}

fn days(h: &mut Holding, here: &mut Village, days: u32) {
    for _ in 0..days {
        play(h, here);
        h.step(here);
    }
}

/// Two made-up empty lots, because the real lists may not be shared.
fn lots(data: &CityData, at: [f64; 2]) -> Vec<Lot> {
    let ring = vec![[0.0, 9.0], [70.0, 9.0], [70.0, 105.0], [0.0, 105.0]];
    let streets = vec![("Test St".into(), vec![[-200.0, 0.0], [200.0, 0.0]])];
    [LotUse::Homes, LotUse::Shops].into_iter().zip(3..).map(|(used_for, key)| Lot { id: format!("made up {key}"), key, used_for, hectares: 0.672, at, zone: data.zone_at(at), ring: ring.clone(), streets: streets.clone(), taken: None }).collect()
}

/// Six projects: the school, the lot next door, and an empty lot for homes and one for shops in each of
/// two cities, unless somebody else is quicker.
fn six(seed: u64) -> (Holding, Village) {
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), seed);
    let home = h.city(&here).data;
    h.list_lots(&here, lots(home, home.local(Site::deep_creek().at)));
    days(&mut h, &mut here, 700);
    let next_door = h.offers(&here).remove(0);
    h.start(&mut here, next_door);
    let other = ["auckland-nz", "leland-nc"][seed as usize % 2];
    h.open(&here, other, || {
        let there = CityData::named(other).unwrap();
        lots(there, there.zones[0].at)
    });
    for city in [Site::deep_creek().city.as_str(), other] {
        for i in 0..2 {
            days(&mut h, &mut here, 50);
            let lot = h.city_named(city).unwrap().lots[i].clone();
            if let Ok(site) = h.on_lot_in(city, &here, &lot) {
                h.start(&mut here, site);
                here.venture.revise(Plan { townhomes: 99, ..Plan::default() }).unwrap();
            }
        }
    }
    (h, here)
}

#[test]
fn a_loaded_game_goes_on_exactly_as_it_would_have() {
    [41, 62].into_par_iter().for_each(|seed| {
        let (mut h, mut here) = six(seed);
        assert_eq!(h.projects(&here).len(), 6, "seed {seed}: somebody else took a lot");
        for part in 0..12 {
            let kept = text(&h, &here);
            let mut game = saved::read(&saved::zip(&kept).unwrap()[..]).unwrap();
            assert!(text(&game.holding, &game.here) == kept, "seed {seed}, part {part}: it comes back as it was");
            days(&mut h, &mut here, 250);
            days(&mut game.holding, &mut game.here, 250);
            assert!(text(&game.holding, &game.here) == text(&h, &here), "seed {seed}, part {part}: it goes on as it would have");
        }
        assert!(h.projects(&here).iter().any(|v| v.venture.opened.is_some()), "seed {seed} never got to open anything");
    });
}

#[test]
fn a_game_keeps_the_city_and_the_lot_it_began_with() {
    let (h, here) = six(3);
    let mut all: serde_json::Value = serde_json::from_slice(text(&h, &here).split(|&b| b == b'\n').nth(1).unwrap()).unwrap();
    // As if the real world had been different when the game began.
    for city in all["holding"]["cities"].as_array_mut().unwrap() {
        city[1]["data"]["zones"][0]["people"] = 123_456.0.into();
    }
    all["here"]["venture"]["site"]["lot"]["ring"][0][0] = (-7.5).into();
    all["here"]["venture"]["site"]["townhomes"]["price"] = 98_765.0.into();
    let line = [&b"{\"format\":1,\"card\":{}}\n"[..], &serde_json::to_vec(&all).unwrap()].concat();
    let game = saved::read(&saved::zip(&line).unwrap()[..]).unwrap();
    for city in ["chesapeake-va", "leland-nc"] {
        assert_eq!(game.holding.city_named(city).unwrap().data.zones[0].people, 123_456.0);
    }
    assert_eq!(game.here.venture.site.lot.as_ref().unwrap().ring[0][0], -7.5);
    assert_eq!(game.here.venture.site.townhomes.price, 98_765.0);
}

#[test]
fn the_list_reads_only_the_card() {
    let (h, here) = Holding::begin(Site::deep_creek(), 1);
    let zipped = saved::zip(&text(&h, &here)).unwrap();
    assert_eq!(saved::card(&zipped[..]).unwrap(), card());
}

/// If this fails, a change has made everybody's saved games useless. See `src/site/saved.rs` for how to
/// add something without doing that. Never write the old files again.
#[test]
fn games_of_older_versions_still_open_and_go_on() {
    let mut seen = 0;
    for file in std::fs::read_dir("tests/saves").unwrap() {
        let path = file.unwrap().path();
        let open = || std::fs::File::open(&path).unwrap();
        saved::card(open()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut game = saved::read(open()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for _ in 0..400 {
            assert_eq!(game.holding.imbalance(&game.here), 0);
            for v in game.holding.projects(&game.here) {
                assert_eq!(v.world.ledger.imbalance(v.world.firm_cash_total()), 0);
            }
            days(&mut game.holding, &mut game.here, 1);
        }
        seen += 1;
    }
    assert!(seen > 0);
}

const RARE: usize = 12;

/// What a project seldom has to remember. Add what is new here before making examples.
fn rare(v: &Village) -> [bool; RARE] {
    let (w, p) = (&v.world, &v.venture);
    [
        v.classroom().is_some(),
        v.owners.as_ref().is_some_and(|o| o.people.iter().any(|a| a.line.is_some())),
        // Somebody has opened a shop with a loan, and shares their sales.
        p.partners.last[Who::Lender as usize] == Some(true),
        w.applicants.iter().any(|a| a.line.is_some_and(|l| l.parent.is_some())),
        !w.renewals.is_empty(),
        w.property.fit.iter().any(|f| matches!(f, Fit::For(_))),
        p.stage == Stage::Refused,
        p.addition.is_some(),
        p.trouble.is_some(),
        p.money_back.is_some(),
        // The first tenants are about to move in.
        p.opened.is_some_and(|d| p.day < d + 2),
        p.site.city != Site::deep_creek().city,
    ]
}

/// Writes games of today to `target/` that have all of that between them. Put them in `tests/saves/`
/// when a game has something new to remember:
/// `cargo test --release --test saves -- --ignored`
#[test]
#[ignore = "only to make new examples"]
fn write_examples() {
    let mut missing = [true; RARE];
    for number in 1.. {
        // Odd numbers have the smaller of the two other cities, which keeps the files small.
        let games = (0..120).into_par_iter().map(|n| {
            let (mut h, mut here) = six(2 * n + 1);
            let mut best = (0, missing, Vec::new());
            for _ in 0..1000 {
                days(&mut h, &mut here, 1);
                let mut left = missing;
                h.projects(&here).iter().for_each(|v| left.iter_mut().zip(rare(v)).for_each(|(l, has)| *l &= !has));
                let new = missing.iter().filter(|m| **m).count() - left.iter().filter(|l| **l).count();
                if new > best.0 {
                    best = (new, left, text(&h, &here));
                }
            }
            best
        });
        let (new, left, text) = games.max_by_key(|g| g.0).unwrap();
        if new == 0 {
            break;
        }
        println!("Example {number} has {new} of them.");
        std::fs::write(format!("target/example-{number}.json.gz"), saved::zip(&text).unwrap()).unwrap();
        missing = left;
    }
    assert_eq!(missing, [false; RARE], "no game had these");
}
