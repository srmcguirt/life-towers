//! A whole game as a file, and back.
//!
//! A saved game is everything the game knows: every project with its books, businesses and settings,
//! and every city with its figures and its list of lots. So a game goes on exactly as it would have
//! without the break, and newer data about the real world never reaches a project that has begun.
//!
//! The file is zipped text in two lines. The first says what the list of saved games shows, so that
//! the list does not have to read the rest.
//!
//! When the game learns to remember something new, old games have to open all the same:
//!
//! * a new field needs `#[serde(default)]`, or a default of its own that plays like the old game
//! * a new setting in `config/sites/` or `config/default.toml`, or a new figure in `data/cities/`,
//!   is filled in from those of today ([`lay_over`])
//! * a setting that is gone, or that means something else now, needs a line in [`site`], [`config`] or
//!   [`cities`] that turns the old one into the new, before the rest is filled in
//! * [`FORMAT`] goes up with anything new that is saved, so that an older version of the game does not
//!   open a newer game and forget what it does not know
//!
//! `tests/saves/` holds games of older versions, and a test plays on with each of them.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Mutex;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::jobs::Rules;
use super::{Holding, Plan, Site, Village};
use crate::city::{City, CityData};
use crate::config::SimConfig;
use crate::world::Money;

/// Goes up with everything new that is saved. A game with a higher number comes from a newer version.
pub const FORMAT: u32 = 3;

/// What the list of saved games says about one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// What the player calls the company that owns the others. Empty if they gave it no name.
    pub company: String,
    /// The project on screen, and how many there are.
    pub place: String,
    pub projects: u32,
    pub date: String,
    pub stage: String,
    /// The shops or homes are open, or work on them has begun.
    pub open: bool,
    pub building: bool,
    /// Only homes are planned there.
    pub homes: bool,
    pub cash: Money,
    pub economy: String,
    pub bank: String,
    /// The bank is about to take it.
    pub trouble: bool,
}

#[derive(Serialize, Deserialize)]
struct Head {
    format: u32,
    /// Kept loose, so that a newer game can still say that it is newer.
    card: Value,
}

#[derive(Serialize)]
struct Written<'a> {
    draft: Plan,
    holding: &'a Holding,
    here: &'a Village,
}

/// A game that has been read.
#[derive(Deserialize)]
pub struct Game {
    /// The plan the player was drawing up for the project on screen.
    pub draft: Plan,
    pub holding: Holding,
    /// The project on screen.
    pub here: Village,
}

/// The game as text, still to be zipped.
pub fn write(card: &Card, draft: Plan, holding: &Holding, here: &Village) -> Vec<u8> {
    let head = Head { format: FORMAT, card: serde_json::to_value(card).expect("a card can be written") };
    let mut out = serde_json::to_vec(&head).expect("a card can be written");
    out.push(b'\n');
    serde_json::to_writer(&mut out, &Written { draft, holding, here }).expect("a game can be written");
    out
}

pub fn zip(text: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut z = GzEncoder::new(Vec::new(), Compression::fast());
    z.write_all(text)?;
    z.finish()
}

const DAMAGED: &str = "The file is damaged.";

fn head(from: &mut impl BufRead) -> Result<Head, String> {
    let mut line = String::new();
    from.read_line(&mut line).map_err(|_| DAMAGED)?;
    let head: Head = serde_json::from_str(&line).map_err(|_| DAMAGED)?;
    if head.format > FORMAT { Err("It was saved by a newer version of the game.".into()) } else { Ok(head) }
}

/// What the list says about a zipped game.
pub fn card(zipped: impl Read) -> Result<Card, String> {
    let head = head(&mut BufReader::new(GzDecoder::new(zipped)))?;
    serde_json::from_value(head.card).map_err(|_| DAMAGED.into())
}

/// Open a zipped game.
pub fn read(zipped: impl Read) -> Result<Game, String> {
    let mut from = BufReader::new(GzDecoder::new(zipped));
    head(&mut from)?;
    let mut text = Vec::new();
    from.read_to_end(&mut text).map_err(|_| DAMAGED)?;
    serde_json::from_slice(&text).map_err(|e| format!("This version of the game cannot read it: {e}"))
}

/// Put saved settings on top of those of today, which only fill in what was not there yet.
fn lay_over(today: &mut Value, saved: Value) {
    match (today, saved) {
        (Value::Object(today), Value::Object(saved)) => {
            for (key, value) in saved {
                lay_over(today.entry(key).or_insert(Value::Null), value);
            }
        }
        (Value::Array(today), Value::Array(saved)) if today.len() == saved.len() => today.iter_mut().zip(saved).for_each(|(a, b)| lay_over(a, b)),
        (today, saved) => *today = saved,
    }
}

fn onto<T: Serialize + DeserializeOwned>(today: &T, saved: Value) -> serde_json::Result<T> {
    let mut all = serde_json::to_value(today)?;
    lay_over(&mut all, saved);
    serde_json::from_value(all)
}

/// What has been read and lasts as long as the program, beside what it was read from.
pub(crate) type Kept<T> = Mutex<Vec<(Value, &'static T)>>;

/// Read something that lasts, unless that was done before. Games are read often, to see whether they
/// can be, and must not take more memory every time.
pub(crate) fn once<T>(kept: &Kept<T>, saved: Value, read: impl FnOnce(Value) -> Result<T, String>) -> Result<&'static T, String> {
    let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = kept.iter().find(|k| k.0 == saved) {
        return Ok(k.1);
    }
    let new: &'static T = Box::leak(Box::new(read(saved.clone())?));
    kept.push((saved, new));
    Ok(new)
}

/// The settings of a project, as they were when it began. What is new comes from the same plot today,
/// or for an empty lot from what holds in its city.
pub(super) fn site<'a, D: Deserializer<'a>>(d: D) -> Result<&'static Site, D::Error> {
    static KEPT: Kept<Site> = Mutex::new(Vec::new());
    let read = |saved: Value| {
        let named = |key: &str| saved[key].as_str().unwrap_or_default();
        let today = [named("id"), "deep-creek"].iter().find_map(|id| Site::moved(id, named("city")));
        onto(today.unwrap_or(Site::deep_creek()), saved).map_err(|e| e.to_string())
    };
    once(&KEPT, Value::deserialize(d)?, read).map_err(D::Error::custom)
}

/// The settings of the economy around a project.
pub(crate) fn config<'a, D: Deserializer<'a>>(d: D) -> Result<SimConfig, D::Error> {
    onto(&SimConfig::default(), Value::deserialize(d)?).map_err(D::Error::custom)
}

/// What building for other companies pays, as it was when the game began.
pub(super) fn rules<'a, D: Deserializer<'a>>(d: D) -> Result<&'static Rules, D::Error> {
    static KEPT: Kept<Rules> = Mutex::new(Vec::new());
    once(&KEPT, Value::deserialize(d)?, |saved| onto(Rules::usual(), saved).map_err(|e| e.to_string())).map_err(D::Error::custom)
}

/// Every city, with the figures it had when the game began.
pub(super) fn cities<'a, D: Deserializer<'a>>(d: D) -> Result<Vec<(String, City)>, D::Error> {
    let mut all = Vec::<(String, Value)>::deserialize(d)?;
    for (name, city) in &mut all {
        if let (Some(today), Some(data)) = (CityData::named(name), city.get_mut("data")) {
            let mut whole = serde_json::to_value(today).map_err(D::Error::custom)?;
            lay_over(&mut whole, data.take());
            *data = whole;
        }
    }
    all.into_iter().map(|(name, city)| Ok((name, serde_json::from_value(city).map_err(D::Error::custom)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_that_are_new_come_from_today_and_all_others_stay_as_they_were() {
        let mut old = Site::deep_creek().clone();
        old.land.price = 1.0;
        old.economy.local[3] = 0.123;
        let mut saved = serde_json::to_value(&old).unwrap();
        saved["shops"].as_object_mut().unwrap().remove("cap_rate");
        let read = site(saved).unwrap();
        assert_eq!((read.land.price, read.economy.local[3]), (1.0, 0.123));
        assert_eq!(read.shops.cap_rate, Site::deep_creek().shops.cap_rate);

        // Each city has settings of its own.
        let there = Site::moved("deep-creek", "leland-nc").unwrap();
        assert_ne!(there.shops.rent, Site::deep_creek().shops.rent);
        let mut saved = serde_json::to_value(there).unwrap();
        saved["id"] = "leland-nc 12".into();
        saved["shops"].as_object_mut().unwrap().remove("rent");
        assert_eq!(site(saved).unwrap().shops.rent, there.shops.rent);

        let mut old = SimConfig::default();
        old.rent.base = 7.25;
        let mut saved = serde_json::to_value(&old).unwrap();
        saved["lease"].as_object_mut().unwrap().remove("applicant_rate");
        assert!(serde_json::from_value::<SimConfig>(saved.clone()).is_err());
        assert_eq!(config(saved).unwrap(), old);
    }

    #[test]
    fn a_game_read_again_and_again_takes_no_more_memory() {
        let saved = serde_json::to_value(Site::corner_lot()).unwrap();
        assert!(std::ptr::eq(site(saved.clone()).unwrap(), site(saved).unwrap()));
    }

    #[test]
    fn a_newer_or_broken_file_says_so() {
        let newer = zip(format!("{{\"format\":{},\"card\":7}}\n", FORMAT + 1).as_bytes()).unwrap();
        assert!(card(&newer[..]).unwrap_err().contains("newer version"));
        assert!(read(&newer[..]).err().unwrap().contains("newer version"));
        for broken in [&b"nothing"[..], &newer[..12]] {
            assert_eq!(read(broken).err().unwrap(), DAMAGED);
        }
    }
}
