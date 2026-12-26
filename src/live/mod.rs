//! Cities made from live data: any town in the world, from whatever public sources know about it.
//!
//! * [`names`] - finding a town by its name
//! * [`census`] - people, jobs and traffic in the United States, as the government counted them
//! * [`world`] - the same for everywhere else, from maps of people, buildings and businesses
//! * [`lots`] - empty lots, from the land records or from open ground on the world map
//! * [`prices`] - what land, building and shops cost there
//!
//! No source covers every town. The best one is tried first, a source that does not work there is
//! passed over for the next, and what nobody counted is estimated. The player can read which part came
//! from where, and how sure it is.
//!
//! What is found is kept as files, and never fetched again, so newer data cannot change a game:
//! `city.json` is like a file in `data/cities/`, `prices.toml` like one in `config/sites/cities/` with the
//! city's section of `config/lots.toml`, `lots.csv` is the list of lots, and `about.json` says where all of it
//! came from. The simulation reads these files and nothing else.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::city::{CityData, Land, Zone};
use crate::config::NS;
use crate::site::map::Point;
use crate::site::overture::Atlas;
use names::{Town, Towns};

mod census;
mod lots;
pub mod names;
mod prices;
mod shape;
pub(crate) mod web;
mod world;

const CONFIG: &str = include_str!("../../config/live.toml");
/// Where the lists of lots and the cities that were found are kept.
pub const HOME: &str = "assets/cities";

/// How far outside a town its neighbors still share its shops and jobs, in kilometres, as in
/// `tools/make_city.py`.
const AROUND: f64 = 8.0;
/// The most neighborhoods a city is divided into. More would only be slower.
const MOST: usize = 600;

/// Tells the player what is being done.
pub type Say<'a> = &'a (dyn Fn(&str) + Sync);

/// How a figure is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sure {
    Counted,
    Mapped,
    Guess,
}

/// Where a part of a city comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub what: String,
    pub from: String,
    pub sure: Sure,
}

impl Source {
    fn new(what: &str, from: &str, sure: Sure) -> Source {
        Source { what: what.to_owned(), from: from.to_owned(), sure }
    }
}

/// A city's file, as in `data/cities/`.
#[derive(Clone, Debug, Serialize)]
struct Sheet {
    name: String,
    code: String,
    currency: String,
    land: Land,
    drive_left: bool,
    credit: String,
    middle: [f64; 2],
    jobs_growth: f64,
    homes_growth: f64,
    limits: Vec<Vec<Point>>,
    zones: Vec<Zone>,
}

/// What prices can be worked out from.
#[derive(Clone, Debug)]
struct Local {
    /// What a typical home is worth, in US dollars.
    home: f64,
    /// Property tax a year, as a share of that.
    tax: f64,
    /// What builders earn next to the whole country.
    wages: f64,
    people: f64,
    /// What is known of a country where nobody counts these for every town.
    abroad: Option<Abroad>,
}

#[derive(Clone, Debug)]
struct Abroad {
    /// What a household in the middle has a year, in US dollars.
    income: f64,
    /// What local goods cost next to the United States.
    level: f64,
    /// What companies pay on what they earn.
    tax: f64,
    /// How much of the country's money makes a US dollar, and how it is written.
    rate: f64,
    money: String,
}

fn whole(zones: &[Zone], of: impl Fn(&Zone) -> f64) -> f64 {
    zones.iter().filter(|z| z.inside).map(of).sum()
}

/// Fewer and larger neighborhoods for a very large city.
fn merge(zones: Vec<Zone>, limits: &[Vec<Point>]) -> Vec<Zone> {
    let (mine, others): (Vec<Zone>, Vec<Zone>) = zones.into_iter().partition(|z| z.inside);
    let spots = |z: &[Zone]| z.iter().map(|z| shape::Spot { at: z.at, weight: z.people + z.all_jobs + 1.0 }).collect::<Vec<_>>();
    let mut out = Vec::new();
    for (all, n) in [(mine, MOST), (others, MOST / 2)] {
        if all.len() <= n {
            out.extend(all);
            continue;
        }
        let inside = all[0].inside;
        let (of, middles) = shape::divide(&spots(&all), n);
        let outlines = if inside { shape::split(limits, &middles) } else { vec![Vec::new(); middles.len()] };
        for (k, (at, outline)) in middles.into_iter().zip(outlines).enumerate() {
            let part: Vec<&Zone> = all.iter().zip(&of).filter(|(_, o)| **o == k).map(|p| p.0).collect();
            out.push(together(&part, at, outline));
        }
    }
    out
}

/// One neighborhood in place of several.
fn together(part: &[&Zone], at: [f64; 2], outline: Vec<Point>) -> Zone {
    let sum = |of: fn(&Zone) -> f64| part.iter().map(|z| of(z)).sum::<f64>();
    let lived_in = sum(|z| z.lived_in);
    let road = part.iter().max_by(|a, b| a.cars.total_cmp(&b.cars)).expect("it is not empty");
    Zone {
        id: part[0].id.clone(),
        at: at.map(|v| (v * 1000.0).round() / 1000.0),
        inside: part[0].inside,
        km2: sum(|z| z.km2),
        people: sum(|z| z.people),
        homes: sum(|z| z.homes),
        lived_in,
        income: (sum(|z| z.lived_in * z.income) / lived_in.max(1.0)).round().max(1.0),
        workers: sum(|z| z.workers),
        jobs: std::array::from_fn::<f64, NS, _>(|s| part.iter().map(|z| z.jobs[s]).sum()),
        all_jobs: sum(|z| z.all_jobs),
        services: sum(|z| z.services),
        cars: road.cars,
        lanes: road.lanes,
        outline,
    }
}

/// Where a found city came from, for the player to read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct About {
    pub name: String,
    /// The town's number in GeoNames.
    pub town: u32,
    /// The day it was made, such as "2026-12-25".
    pub made: String,
    pub from: Vec<Source>,
}

/// A city made from live data.
pub struct Found {
    /// The name of its folder, by which the rest of the game knows it.
    pub slug: String,
    pub data: CityData,
    pub about: About,
    /// Settings that are laid over Deep Creek's, and the rules for lots there.
    pub(crate) prices: toml::Table,
    pub(crate) lots: toml::Table,
    /// What it was read from, for the folders of saved games: all of [`FILES`] but the lots.
    text: [String; 3],
}

const LOTS: &str = "lots.csv";
const ABOUT: &str = "about.json";
/// Whom to thank for a list of lots that was made for a city that comes with the game.
const THANKS: &str = "credit.txt";
/// In the order they are written. The last one says that all of them are there.
const FILES: [&str; 4] = [LOTS, "prices.toml", "city.json", ABOUT];

/// What the source of the empty lots is about.
const EMPTY: &str = "Empty lots";

impl Found {
    /// Do its lots come from land records? Otherwise they are open ground on the map.
    pub fn has_real_lots(&self) -> bool {
        self.about.from.iter().any(|s| s.what == EMPTY && s.sure == Sure::Counted)
    }

    /// A city from the text of its files. Whatever is wrong with them is found here, not in the middle of a game.
    pub fn read(slug: &str, city: &str, prices: &str, about: &str) -> Result<Found, String> {
        let mut all: toml::Table = toml::from_str(prices).map_err(|e| e.to_string())?;
        let Some(toml::Value::Table(lots)) = all.remove("lots") else { return Err("there are no rules for its lots".into()) };
        let text = [prices, city, about].map(str::to_owned);
        let found = Found { slug: slug.to_owned(), data: CityData::read(city)?, about: serde_json::from_str(about).map_err(|e| e.to_string())?, prices: all, lots, text };
        if !found.data.zones.iter().any(|z| z.inside) {
            return Err("it has no neighborhoods".into());
        }
        crate::site::lots::check(&found)?;
        Ok(found)
    }

    fn open(home: &Path, slug: &str) -> Result<Found, String> {
        let text = |name: &str| std::fs::read_to_string(home.join(slug).join(name)).map_err(|e| format!("{name}: {e}"));
        Found::read(slug, &text("city.json")?, &text("prices.toml")?, &text(ABOUT)?)
    }
}

/// A city that was found, and the rest of it once somebody has asked for it. They last as long as the program, as
/// those that come with the game do.
struct Known {
    slug: &'static str,
    name: &'static str,
    /// The town's number and the day it was made. A city that was made again is not the same.
    made: (u32, String),
    home: PathBuf,
    open: Option<&'static Found>,
}

static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());

fn known() -> std::sync::MutexGuard<'static, Vec<Known>> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Look for cities that were found before in a folder, such as [`HOME`] or that of a saved game. They take the
/// place of others by the same name, so a saved game goes on with the cities it began with.
pub fn look_in(home: &Path) {
    let all = std::fs::read_dir(home).into_iter().flatten().flatten().filter_map(|e| {
        let about: About = serde_json::from_slice(&std::fs::read(e.path().join(ABOUT)).ok()?).ok()?;
        Some((e.file_name().into_string().ok()?, about))
    });
    for (slug, about) in all.collect::<Vec<_>>() {
        let (made, mut known) = ((about.town, about.made), known());
        if known.iter().all(|k| k.slug != slug || k.made != made) {
            known.retain(|k| k.slug != slug);
            known.push(Known { slug: slug.leak(), name: about.name.leak(), made, home: home.to_owned(), open: None });
        }
    }
}

/// The slug and the name of every city that was found, by name.
pub fn all() -> Vec<(&'static str, &'static str)> {
    let mut all: Vec<_> = known().iter().map(|k| (k.slug, k.name)).collect();
    all.sort_by_key(|k| k.1);
    all
}

/// A city that was found. None if there is none by that name, or if its files are broken.
pub fn named(slug: &str) -> Option<&'static Found> {
    let mut known = known();
    let k = known.iter_mut().find(|k| k.slug == slug)?;
    if k.open.is_none() {
        match Found::open(&k.home, slug) {
            Ok(f) => k.open = Some(Box::leak(Box::new(f))),
            Err(e) => {
                eprintln!("{} cannot be opened: {e}", k.name);
                known.retain(|k| k.slug != slug);
                return None;
            }
        }
    }
    k.open
}

/// Let the game know a city that is only held in memory.
pub fn add(found: Found) -> &'static Found {
    know(found, Path::new(""))
}

fn know(found: Found, home: &Path) -> &'static Found {
    let found: &'static Found = Box::leak(Box::new(found));
    let mut known = known();
    known.retain(|k| k.slug != found.slug);
    known.push(Known { slug: &found.slug, name: &found.data.name, made: (found.about.town, found.about.made.clone()), home: home.to_owned(), open: Some(found) });
    found
}

/// Keep a copy of a city that was found in the folder of a saved game, unless it is there. The game itself holds the
/// lots.
pub fn copy(slug: &str, to: &Path) -> std::io::Result<()> {
    let to = to.join(slug);
    let Some(found) = named(slug).filter(|_| !to.join(ABOUT).exists()) else { return Ok(()) };
    FILES[1..].iter().zip(&found.text).try_for_each(|(name, text)| keep(&to.join(name), text.as_bytes()))
}

/// Write a file under another name first, so that nobody ever finds half of it.
pub(crate) fn keep(to: &Path, all: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(to.parent().expect("a file in a folder"))?;
    let part = to.with_extension(format!("part{}", std::process::id()));
    std::fs::write(&part, all)?;
    std::fs::rename(&part, to)
}

/// Year, month and day of today.
fn today() -> (u32, u32, u32) {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as u32;
    // From days since 1970 to a date: https://howardhinnant.github.io/date_algorithms.html
    let z = days + 719_468;
    let (era, of_era) = (z / 146_097, z % 146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day = of_era - (365 * year + year / 4 - year / 100);
    let m = (5 * day + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (year + era * 400 + (month <= 2) as u32, month, day - (153 * m + 2) / 5 + 1)
}

/// Make a city out of a town, or open it if that was done before. A town that comes with the game is not made again.
pub fn find(home: &Path, town: &Town, say: Say) -> Result<&'static str, String> {
    find_from(home, town, true, say)
}

/// The same, but without the census if so wanted, to see how close the sources for the rest of the world come.
pub fn find_from(home: &Path, town: &Town, census: bool, say: Say) -> Result<&'static str, String> {
    let mut slug = town.slug();
    if let Some(c) = CityData::all().iter().find(|c| c.0 == slug) {
        return Ok(c.0);
    }
    if let Some(f) = named(&slug) {
        if f.about.town == town.id {
            return Ok(&f.slug);
        }
        // Another town of that name.
        slug = format!("{slug}-{}", town.id);
        if let Some(f) = named(&slug) {
            return Ok(&f.slug);
        }
    }
    let web = web::agent();
    let atlas = Atlas::newest()?;
    let (year, month, day) = today();
    let anywhere = || world::town(&web, &atlas, town, year, say);
    let (sheet, local, mut from) = if census && town.country[0] == "US" {
        census::town(&web, town, year, say).or_else(|e| {
            eprintln!("Nothing from the Census Bureau: {e}");
            say("The census has too little about this town, so maps of the world stand in for it");
            anywhere()
        })?
    } else {
        anywhere()?
    };
    let city = serde_json::to_string(&sheet).map_err(|e| e.to_string())?;
    let data = CityData::read(&city)?;
    let (lots, credit, source) = lots::list(&web, &atlas, town, &data, say)?;
    from.push(source);
    from.extend(prices::sources(&local));
    say("Working out rents and prices");
    let prices = prices::text(town, &data, &local, &credit);
    let about = About { name: sheet.name, town: town.id, made: format!("{year}-{month:02}-{day:02}"), from };
    let about = serde_json::to_string_pretty(&about).map_err(|e| e.to_string())?;
    let found = Found::read(&slug, &city, &prices, &about)?;
    for (name, text) in FILES.iter().zip([&lots, &prices, &city, &about]) {
        keep(&home.join(&slug).join(name), text.as_bytes()).map_err(|e| format!("{name} could not be written: {e}"))?;
    }
    Ok(&know(found, home).slug)
}

/// A city by the name of its folder, or else by the name of the town, such as "Boise, Idaho". One that is not known
/// yet is made.
pub fn any(name: &str, say: Say) -> Result<&'static str, String> {
    let home = Path::new(HOME);
    look_in(home);
    let known = CityData::all().iter().map(|c| c.0).chain(all().into_iter().map(|c| c.0)).find(|c| *c == name);
    known.map_or_else(|| find(home, Towns::here(home)?.look_up(name, 1).first().ok_or("no town is called that")?, say), Ok)
}

/// Make a list of empty lots for a city that is known but has none.
pub fn find_lots(home: &Path, slug: &str, town: &Town, say: Say) -> Result<(), String> {
    let data = CityData::named(slug).ok_or("an unknown city")?;
    let (text, credit, _) = lots::list(&web::agent(), &Atlas::newest()?, town, data, say)?;
    [(THANKS, &credit), (LOTS, &text)].into_iter().try_for_each(|(name, text)| keep(&home.join(slug).join(name), text.as_bytes())).map_err(|e| e.to_string())
}

/// Whom to thank for a city's empty lots.
pub fn lots_credit(home: &Path, slug: &str) -> String {
    std::fs::read_to_string(home.join(slug).join(THANKS)).unwrap_or_else(|_| crate::site::lots::credit(slug).to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_date_is_right() {
        let (y, m, d) = super::today();
        assert!((2026..2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d));
    }
}
