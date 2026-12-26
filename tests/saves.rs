//! A saved game goes on as if it had never been put away, and games of older versions still open.

use std::fs::File;
use std::io::{BufRead, BufReader};

use flate2::read::GzDecoder;
use life_towers::city::{CityData, Lot, LotUse};
use life_towers::live::{self, Found};
use life_towers::site::jobs::Step;
use life_towers::site::saved::{self, Card, Game};
use life_towers::site::{Account, Contract, Deal, Holding, Job, Plan, Site, Stage, Village, Who, Work};
use life_towers::{Answer, Fit, Sector};
use rayon::prelude::*;

fn card() -> Card {
    Card { company: "Oak & Sons".into(), place: "Deep Creek".into(), projects: 1, date: "1 Jan 2027".into(), stage: "Open".into(), open: true, building: false, homes: false, cash: 5, economy: "Normal".into(), bank: "No loan yet".into(), trouble: false }
}

fn text(h: &Holding, here: &Village) -> Vec<u8> {
    saved::write(&card(), here.venture.plan, h, here)
}

/// Look after every project, and leave out nothing that a game has to remember: promises, classes, new
/// owners who share their sales, later buildings, better shops, tenants who come without an agent, and
/// buildings for other companies.
fn play(h: &mut Holding, here: &mut Village) {
    let back = here.number;
    for number in 0..h.projects(here).len() as u32 {
        h.go(here, number);
        let v = &mut here.venture;
        match v.stage {
            Stage::Planning | Stage::Refused => {
                // The player wants to own more of one place than investors ask for.
                if number == 1 {
                    v.bring(0.3).unwrap();
                }
                let _ = v.submit();
            }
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
        // Somebody looks after one place from the first day, and after another once there are too many.
        if number == 3 || number == 1 && v.opened.is_some_and(|d| day > d + 700) {
            let _ = here.hire(Some(number as usize / 2));
        }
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
    if here.world.tick % 45 == 0 {
        work(h, here);
    }
}

/// Build for whoever asks, with each contract in turn, but never with the money for the player's own places.
fn work(h: &mut Holding, here: &mut Village) {
    let cities: Vec<String> = h.open_cities().map(str::to_owned).collect();
    for o in cities.iter().flat_map(|c| h.job_offers(here, c)).collect::<Vec<_>>() {
        let (turn, spare) = (h.jobs.all.len(), here.venture.balance(Account::Holding) / 2);
        let next = (0..3).map(|k| Contract::ALL[(turn + k) % 3]).find(|&c| h.can_sign(here, &o, c).is_ok() && o.terms(h.jobs.rules, c).cash < spare);
        // Two of them can want the same lot, and then only one gets it.
        if let Some(c) = next.filter(|_| turn < 12)
            && let Ok(number) = h.sign(here, &o, c)
        {
            let _ = h.hand_to_helper(here, number, number % 3 == 1);
            let _ = h.hurry(here, number);
        }
    }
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

/// Let the game know a city that was made from live data, by a name that no other test uses.
fn found(slug: &str) {
    let text = |file: &str| std::fs::read_to_string(format!("tests/found/oakfield-xx/{file}")).unwrap();
    live::add(Found::read(slug, &text("city.json"), &text("prices.toml"), &text("about.json")).unwrap());
}

fn six(seed: u64) -> (Holding, Village) {
    six_in(["auckland-nz", "leland-nc"][seed as usize % 2], seed)
}

/// Six projects: the school, the lot next door, and an empty lot for homes and one for shops in each of
/// two cities, unless somebody else is quicker or the player does not have their part of the money.
fn six_in(other: &str, seed: u64) -> (Holding, Village) {
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), seed);
    let home = h.city(&here).data;
    h.list_lots(&here, lots(home, home.local(Site::deep_creek().at)));
    days(&mut h, &mut here, 700);
    // People here think well of the player, so investors ask for less than from somebody new.
    here.venture.partners.trust = [80.0; 5];
    let next_door = h.offers(&here).remove(0);
    h.start(&mut here, next_door).unwrap();
    h.open(&here, other, || {
        let there = CityData::named(other).unwrap();
        lots(there, there.zones[0].at)
    });
    for city in [Site::deep_creek().city.as_str(), other] {
        for i in 0..2 {
            days(&mut h, &mut here, 50);
            let lot = h.city_named(city).unwrap().lots[i].clone();
            if let Ok(site) = h.on_lot_in(city, &here, &lot)
                && h.start(&mut here, site).is_ok()
            {
                here.venture.revise(Plan { townhomes: 99, ..Plan::default() }).unwrap();
            }
        }
    }
    (h, here)
}

#[test]
fn a_loaded_game_goes_on_exactly_as_it_would_have() {
    found("oakfield-loaded");
    [("leland-nc", 41), ("auckland-nz", 52), ("oakfield-loaded", 41)].into_par_iter().for_each(|(other, seed)| {
        let (mut h, mut here) = six_in(other, seed);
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
        assert!(Contract::ALL.iter().all(|&c| h.jobs.all.iter().any(|j| j.contract == c && j.opened.is_some())), "seed {seed} never tried every contract");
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

/// The games in `tests/saves/`, and the format each is in.
fn examples() -> Vec<(u64, Game)> {
    let files = std::fs::read_dir("tests/saves").unwrap().map(|f| f.unwrap().path());
    files
        .map(|path| {
            let open = || File::open(&path).unwrap();
            saved::card(open()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let mut head = String::new();
            BufReader::new(GzDecoder::new(open())).read_line(&mut head).unwrap();
            let head: serde_json::Value = serde_json::from_str(&head).unwrap();
            (head["format"].as_u64().unwrap(), saved::read(open()).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        })
        .collect()
}

/// If this fails, a change has made everybody's saved games useless. See `src/site/saved.rs` for how to
/// add something without doing that. Never write the old files again.
#[test]
fn games_of_older_versions_still_open_and_go_on() {
    let all = examples();
    assert!(!all.is_empty());
    for (format, mut game) in all {
        for v in game.holding.projects(&game.here).into_iter().filter(|_| format == 1) {
            // Everybody brought the same part then, and nobody was short of time.
            let p = &v.venture;
            assert!(p.share() == p.site.player.share && p.manager.is_none() && p.wasted() == 0.0);
        }
        for _ in 0..400 {
            assert_eq!(game.holding.imbalance(&game.here), 0);
            for v in game.holding.projects(&game.here) {
                assert_eq!(v.world.ledger.imbalance(v.world.firm_cash_total()), 0);
            }
            days(&mut game.holding, &mut game.here, 1);
        }
    }
}

const RARE: usize = 26;

/// What a project seldom has to remember. Add what is new here before making examples.
fn rare(h: &Holding, v: &Village) -> [bool; RARE] {
    let (w, p) = (&v.world, &v.venture);
    let job = |is: &dyn Fn(&Job) -> bool| h.jobs.all.iter().any(is);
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
        p.manager.is_some(),
        // The player has too little time for it.
        p.wasted() > 0.0,
        // Investors ask for less than from somebody new, and the player brings more than they ask for.
        p.asked < p.site.player.share,
        p.share() > p.asked,
        // It is in a city that does not come with the game.
        CityData::all().iter().all(|c| c.0 != p.site.city),
        // Buildings for other companies: going up, run by somebody else, late, and with each contract.
        job(&|j| j.step == Step::Building && !j.helper),
        job(&|j| j.step == Step::Building && j.helper),
        job(&|j| j.step == Step::Building && j.hurried > 0),
        job(&|j| j.opened.is_some_and(|d| d > j.promised)),
        job(&|j| j.step == Step::Open && j.contract == Contract::Manage),
        job(&|j| j.step == Step::Open && j.contract == Contract::Share),
        job(&|j| j.step == Step::Open && j.contract == Contract::Land),
        job(&|j| j.step == Step::Empty),
        job(&|j| j.step == Step::Over),
    ]
}

/// What none of a game's projects has either.
fn without(mut missing: [bool; RARE], h: &Holding, here: &Village) -> [bool; RARE] {
    h.projects(here).iter().for_each(|v| missing.iter_mut().zip(rare(h, v)).for_each(|(m, has)| *m &= !has));
    missing
}

/// Writes games of today to `target/` with what the ones in `tests/saves/` do not have yet. Put them
/// there when a game has something new to remember:
/// `cargo test --release --test saves -- --ignored`
#[test]
#[ignore = "only to make new examples"]
fn write_examples() {
    found("oakfield-away");
    let mut missing = examples().iter().fold([true; RARE], |missing, (_, g)| without(missing, &g.holding, &g.here));
    for number in 1.. {
        // Small cities keep the files small.
        let games = (0..120).into_par_iter().map(|n| {
            let (mut h, mut here) = six_in(["leland-nc", "oakfield-away"][n as usize % 2], n);
            let mut best = (0, missing, Vec::new());
            for _ in 0..1000 {
                days(&mut h, &mut here, 1);
                let left = without(missing, &h, &here);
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
