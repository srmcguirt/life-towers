//! A saved game goes on as if it had never been put away, and games of older versions still open.

use life_towers::city::{Lot, LotUse};
use life_towers::site::saved::{self, Card};
use life_towers::site::{Holding, Plan, Site, Stage, Village, Who};

fn card() -> Card {
    Card { company: "Oak & Sons".into(), place: "Deep Creek".into(), projects: 1, date: "1 Jan 2027".into(), stage: "Open".into(), open: true, building: false, homes: false, cash: 5, economy: "Normal".into(), bank: "No loan yet".into(), trouble: false }
}

fn text(h: &Holding, here: &Village) -> Vec<u8> {
    saved::write(&card(), here.venture.plan, h, here)
}

/// Look after every project, promises and later buildings included.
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
    }
    h.go(here, back);
}

fn days(h: &mut Holding, here: &mut Village, days: u32) {
    for _ in 0..days {
        play(h, here);
        h.step(here);
    }
}

/// A made-up empty lot, because the real list may not be shared.
fn lot(h: &Holding, here: &Village) -> Lot {
    let data = h.city(here).data;
    let at = data.local(Site::deep_creek().at);
    let ring = vec![[0.0, 9.0], [70.0, 9.0], [70.0, 105.0], [0.0, 105.0]];
    Lot { id: "made up".into(), key: 3, used_for: LotUse::Homes, hectares: 0.672, at, zone: data.zone_at(at), ring, streets: vec![("Test St".into(), vec![[-200.0, 0.0], [200.0, 0.0]])], taken: None }
}

/// Three projects: the school, the lot next door and an empty lot in the city.
fn three(seed: u64) -> (Holding, Village) {
    let (mut h, mut here) = Holding::begin(Site::deep_creek(), seed);
    let empty = lot(&h, &here);
    h.list_lots(&here, vec![empty.clone()]);
    days(&mut h, &mut here, 700);
    let next_door = h.offers(&here).remove(0);
    h.start(&mut here, next_door);
    days(&mut h, &mut here, 100);
    // Somebody else may have been quicker, but not with this luck.
    let site = h.on_lot(&here, &h.city(&here).lots[0].clone()).expect("the lot is still empty");
    h.start(&mut here, site);
    here.venture.revise(Plan { townhomes: 99, ..Plan::default() }).unwrap();
    (h, here)
}

#[test]
fn a_loaded_game_goes_on_exactly_as_it_would_have() {
    for seed in [3, 52] {
        let (mut h, mut here) = three(seed);
        for part in 0..12 {
            let kept = text(&h, &here);
            let mut game = saved::read(&saved::zip(&kept).unwrap()[..]).unwrap();
            assert!(text(&game.holding, &game.here) == kept, "seed {seed}, part {part}: it comes back as it was");
            days(&mut h, &mut here, 250);
            days(&mut game.holding, &mut game.here, 250);
            assert!(text(&game.holding, &game.here) == text(&h, &here), "seed {seed}, part {part}: it goes on as it would have");
        }
        assert!(h.projects(&here).iter().any(|v| v.venture.opened.is_some()), "seed {seed} never got to open anything");
    }
}

#[test]
fn a_game_keeps_the_city_and_the_lot_it_began_with() {
    let (h, here) = three(3);
    let mut all: serde_json::Value = serde_json::from_slice(text(&h, &here).split(|&b| b == b'\n').nth(1).unwrap()).unwrap();
    // As if the real world had been different when the game began.
    all["holding"]["cities"][0][1]["data"]["zones"][0]["people"] = 123_456.0.into();
    all["here"]["venture"]["site"]["lot"]["ring"][0][0] = (-7.5).into();
    all["here"]["venture"]["site"]["townhomes"]["price"] = 98_765.0.into();
    let line = [&b"{\"format\":1,\"card\":{}}\n"[..], &serde_json::to_vec(&all).unwrap()].concat();
    let game = saved::read(&saved::zip(&line).unwrap()[..]).unwrap();
    assert_eq!(game.holding.city(&game.here).data.zones[0].people, 123_456.0);
    assert_eq!(game.here.venture.site.lot.as_ref().unwrap().ring[0][0], -7.5);
    assert_eq!(game.here.venture.site.townhomes.price, 98_765.0);
}

#[test]
fn the_list_reads_only_the_card() {
    let (h, here) = Holding::begin(Site::deep_creek(), 1);
    let zipped = saved::zip(&text(&h, &here)).unwrap();
    assert_eq!(saved::card(&zipped[..]).unwrap(), card());
}

#[test]
fn a_game_whose_money_does_not_add_up_is_refused() {
    let (h, here) = Holding::begin(Site::deep_creek(), 1);
    let kept = String::from_utf8(text(&h, &here)).unwrap();
    let forged = kept.replacen("\"Holding\":", "\"Holding\":1", 1);
    assert!(forged != kept);
    assert!(saved::read(&saved::zip(forged.as_bytes()).unwrap()[..]).err().unwrap().contains("does not add up"));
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
            days(&mut game.holding, &mut game.here, 1);
            assert_eq!(game.holding.imbalance(&game.here), 0);
        }
        seen += 1;
    }
    assert!(seen > 0);
}

/// Writes a game of today to `target/`, to be put in `tests/saves/` when the format changes:
/// `cargo test --release --test saves -- --ignored`
#[test]
#[ignore = "only to make a new example"]
fn write_an_example() {
    let (mut h, mut here) = three(3);
    days(&mut h, &mut here, 900);
    std::fs::write("target/example-save.json.gz", saved::zip(&text(&h, &here)).unwrap()).unwrap();
}
