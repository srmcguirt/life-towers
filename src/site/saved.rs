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
//! * a new setting in `config/sites/`, or a new figure in `data/cities/`, is filled in from the
//!   settings of today ([`lay_over`])
//! * a change that needs more than that gets a new [`FORMAT`], and [`read`] has to tell them apart
//!
//! `tests/saves/` holds games of older versions, and a test plays on with each of them.

use std::io::{BufRead, BufReader, Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::{Holding, Plan, Site, Village};
use crate::city::{City, CityData};
use crate::world::Money;

/// How the file is laid out. A game with a higher number comes from a newer version.
pub const FORMAT: u32 = 1;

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
    let game: Game = serde_json::from_slice(&text).map_err(|e| format!("This version of the game cannot read it: {e}"))?;
    let all = game.holding.projects(&game.here);
    let books = game.holding.imbalance(&game.here) == 0 && all.iter().all(|v| v.world.ledger.imbalance(v.world.firm_cash_total()) == 0);
    if books { Ok(game) } else { Err("Its money does not add up, so the file is damaged.".into()) }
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

/// The settings of a project, as they were when it began.
pub(super) fn site<'a, D: Deserializer<'a>>(d: D) -> Result<&'static Site, D::Error> {
    // A project's settings last as long as the game.
    onto(Site::deep_creek(), Value::deserialize(d)?).map(|s| &*Box::leak(Box::new(s))).map_err(D::Error::custom)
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
        let read = onto(Site::deep_creek(), saved).unwrap();
        assert_eq!((read.land.price, read.economy.local[3]), (1.0, 0.123));
        assert_eq!(read.shops.cap_rate, Site::deep_creek().shops.cap_rate);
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
