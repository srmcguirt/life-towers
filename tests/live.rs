//! Cities made from live data: how the game keeps them and builds in them. The town in `tests/found/` is
//! made up, and nothing here goes on the web.

use std::fs;
use std::path::{Path, PathBuf};

use life_towers::city::{CityData, LotUse};
use life_towers::live::{self, Found};
use life_towers::site::{Holding, Plan, Site, Stage, Village};

const TOWN: &str = "tests/found/oakfield-xx";

/// A folder for one test, gone when the test is over.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let f = std::env::temp_dir().join(format!("life-towers-live-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&f);
        Folder(f)
    }

    /// The made-up town under another name, with some of its text changed.
    fn town(&self, slug: &str, change: [&str; 2]) {
        fs::create_dir_all(self.0.join(slug)).unwrap();
        for file in ["about.json", "city.json", "prices.toml", "lots.csv"] {
            let text = fs::read_to_string(Path::new(TOWN).join(file)).unwrap();
            fs::write(self.0.join(slug).join(file), text.replace(change[0], change[1])).unwrap();
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(file: &str) -> String {
    fs::read_to_string(Path::new(TOWN).join(file)).unwrap()
}

fn rent(slug: &str) -> f64 {
    let (mut h, here) = Holding::begin(Site::corner_lot(), 5);
    h.open(&here, slug, || CityData::named(slug).unwrap().lots(&Path::new(TOWN).join("lots.csv")).unwrap());
    let lot = h.city_named(slug).unwrap().lots.iter().find(|l| l.used_for == LotUse::Shops).unwrap();
    h.on_lot_in(slug, &here, lot).unwrap().shops.rent
}

#[test]
fn a_city_that_was_found_can_be_built_in_like_any_other() {
    live::look_in(Path::new("tests/found"));
    assert!(live::all().contains(&("oakfield-xx", "Oakfield, Nowhere")));
    let data = CityData::named("oakfield-xx").unwrap();
    let play = |used_for: LotUse| {
        let (mut h, mut here) = Holding::begin(Site::corner_lot(), 7);
        h.open(&here, "oakfield-xx", || data.lots(&Path::new(TOWN).join("lots.csv")).unwrap());
        let lot = h.city_named("oakfield-xx").unwrap().lots.iter().find(|l| l.used_for == used_for).unwrap().clone();
        let site = h.on_lot_in("oakfield-xx", &here, &lot).unwrap();
        assert_eq!((site.city.as_str(), site.player.tax_rate, site.shops.cap_rate), ("oakfield-xx", 0.19, 0.07));
        assert!(site.address.ends_with("Oakfield, Nowhere") && site.partners.office.name.starts_with("Oakfield"));
        // Whatever the city's file does not say costs what things cost in that country.
        assert_eq!(site.pursuit.meeting, 0.8 * Site::corner_lot().pursuit.meeting);
        h.start(&mut here, site).unwrap();
        here.venture.revise(Plan::first(here.venture.site)).unwrap();
        for _ in 0..8 * 365 {
            step(&mut h, &mut here);
            assert_eq!(h.imbalance(&here), 0);
        }
        (here.venture.stage, h.imbalance(&here), h.city_named("oakfield-xx").unwrap().people())
    };
    let [shops, homes] = [LotUse::Shops, LotUse::Homes].map(play);
    assert!(matches!(shops.0, Stage::Open) && matches!(homes.0, Stage::Sold), "{shops:?} {homes:?}");
    assert_eq!(shops, play(LotUse::Shops), "the same seed gives the same game");
    // It grows about as fast as its file says.
    let grown = (shops.2 / data.zones.iter().filter(|z| z.inside).map(|z| z.people).sum::<f64>()).powf(1.0 / 8.0) - 1.0;
    assert!((0.004..0.02).contains(&grown), "{grown}");
}

fn step(h: &mut Holding, here: &mut Village) {
    let v = &mut here.venture;
    match v.stage {
        Stage::Planning | Stage::Refused => drop(v.submit()),
        Stage::Ready => drop(v.close_loan()),
        _ => {}
    }
    if v.trouble.is_some() && v.ask_for_time().is_err() {
        let _ = v.rescue();
    }
    here.world.letting_agent = true;
    h.step(here);
}

#[test]
fn a_saved_game_keeps_its_own_city_whatever_is_found_later() {
    let (home, game) = (Folder::new("home"), Folder::new("game"));
    let slug = "oakfield-one";
    home.town(slug, ["", ""]);
    live::look_in(&home.0);
    let first = live::named(slug).unwrap();
    let before = rent(slug);
    live::copy(slug, &game.0).unwrap();
    assert!(!game.0.join(slug).join("lots.csv").exists(), "the game itself holds the lots");

    // The town is found again when shops there have become dearer.
    home.town(slug, ["rent = 24.5", "rent = 49.0"]);
    live::look_in(&home.0);
    assert!(std::ptr::eq(live::named(slug).unwrap(), first), "it was made on the same day, so it is the same");
    let about = text("about.json").replace("2026-12-25", "2027-03-01");
    fs::write(home.0.join(slug).join("about.json"), about).unwrap();
    live::look_in(&home.0);
    assert!((rent(slug) / before - 2.0).abs() < 0.01);
    // The copy beside the game is never written again.
    live::copy(slug, &game.0).unwrap();
    live::look_in(&game.0);
    assert_eq!((live::named(slug).unwrap().about.made.as_str(), rent(slug)), ("2026-12-25", before));
    live::look_in(&home.0);
    assert_eq!(live::named(slug).unwrap().about.made, "2027-03-01");
}

/// Files can be damaged, or come from a newer version. That must show when a city is opened, and not in
/// the middle of a game.
#[test]
fn a_city_with_broken_files_is_not_opened() {
    let [city, prices, about] = ["city.json", "prices.toml", "about.json"].map(text);
    assert!(Found::read("oakfield", &city, &prices, &about).is_ok());
    let broken = [
        (city.replace("\"zones\"", "\"zone\""), prices.clone()),
        (city.replace("\"inside\": true", "\"inside\": false"), prices.clone()),
        (city[..city.len() / 2].to_owned(), prices.clone()),
        (city.clone(), prices.replace("[lots]", "[lot]")),
        (city.clone(), prices.replace("rent = 24.5", "rent = \"much\"")),
        (city.clone(), prices.replace("credit = \"", "credits = \"")),
        (city.clone(), prices.replace("shops = 45", "shops = \"45\"")),
        (city.clone(), String::new()),
    ];
    for (k, (city, prices)) in broken.iter().enumerate() {
        assert!(Found::read("oakfield", city, prices, &about).is_err(), "number {k}");
    }
    assert!(Found::read("oakfield", &city, &prices, "{}").is_err());

    let home = Folder::new("broken");
    home.town("oakfield-broken", ["\"zones\"", "\"zone\""]);
    live::look_in(&home.0);
    assert!(live::all().iter().any(|c| c.0 == "oakfield-broken"), "its name is known before it is opened");
    assert!(live::named("oakfield-broken").is_none() && CityData::named("oakfield-broken").is_none());
    assert!(live::all().iter().all(|c| c.0 != "oakfield-broken"));
}

#[test]
fn lots_found_later_are_as_if_they_had_been_there_from_the_start() {
    live::look_in(Path::new("tests/found"));
    let lots = || CityData::named("oakfield-xx").unwrap().lots(&Path::new(TOWN).join("lots.csv")).unwrap();
    let after = |late: bool| {
        let (mut h, mut here) = Holding::begin(Site::corner_lot(), 3);
        h.open(&here, "oakfield-xx", || if late { Vec::new() } else { lots() });
        for _ in 0..600 {
            h.step(&mut here);
        }
        if late {
            h.found_lots(&here, "oakfield-xx", lots());
        }
        let city = h.city_named("oakfield-xx").unwrap();
        (city.lots.clone(), city.people(), city.month)
    };
    assert_eq!(after(true), after(false));
    // A city in which the player builds is not begun again.
    let (mut h, mut here) = Holding::begin(Site::corner_lot(), 3);
    for _ in 0..600 {
        h.step(&mut here);
    }
    let home = here.venture.site.city.clone();
    let people = h.city(&here).people();
    h.found_lots(&here, &home, lots());
    assert_eq!((h.city(&here).people(), h.city(&here).lots.len()), (people, 10));
}
