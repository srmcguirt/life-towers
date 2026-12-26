//! Every town in the world by name, from GeoNames. The list is downloaded once and searched on the
//! player's own computer, so nobody learns what they type.

use std::path::Path;

use super::web;

const HOME: &str = "https://download.geonames.org/export/dump";
/// Towns from this size on can also be found by the names they have in other languages.
const KNOWN: u32 = 15_000;

/// Can the game show all of these letters? Its fonts have those of Europe, America and Vietnam.
pub fn readable(name: &str) -> bool {
    name.chars().all(|c| matches!(c,
        ' '..='\u{24f}' | '\u{2bb}' | '\u{2bc}' | '\u{1e80}'..='\u{1e85}' | '\u{1ea0}'..='\u{1ef9}'
        | '\u{386}' | '\u{388}'..='\u{38a}' | '\u{38c}' | '\u{38e}'..='\u{3a1}' | '\u{3a3}'..='\u{3ce}'
        | '\u{400}'..='\u{45f}' | '\u{490}'..='\u{4f9}'
        | '–'..='―' | '‘'..='‚' | '“'..='„' | '†'..='•' | '…'))
}

/// A town that can become a city in the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Town {
    /// Its number in the list.
    pub id: u32,
    pub name: String,
    /// The same without accents.
    pub plain: String,
    /// The state or province: its code and its name.
    pub region: [String; 2],
    /// The country: its code in two letters and its name.
    pub country: [String; 2],
    /// Latitude and longitude.
    pub at: [f64; 2],
    pub people: u32,
    /// Names in other languages, if it is large.
    pub(super) also: String,
}

impl Town {
    /// "Boise, Idaho" and "Donabate, Ireland", as the cities that come with the game are called.
    pub fn full(&self) -> String {
        format!("{}, {}", self.name, if self.country[0] == "US" { &self.region[1] } else { &self.country[1] })
    }

    /// The name of its folder: "boise-id" or "donabate-ie".
    pub fn slug(&self) -> String {
        let words = format!("{} {}", self.plain, if self.country[0] == "US" { &self.region[0] } else { &self.country[0] });
        let letters: String = words.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
        letters.split_whitespace().collect::<Vec<_>>().join("-")
    }
}

pub struct Towns(Vec<Town>);

impl Towns {
    /// The kept copy of the list, or else a new one from the web.
    pub fn here(home: &Path) -> Result<Towns, String> {
        let web = web::agent();
        let file = |name: &str| -> Result<Vec<u8>, String> {
            let kept = home.join("towns").join(name);
            if let Ok(all) = std::fs::read(&kept) {
                return Ok(all);
            }
            let all = web::get(&web, &format!("{HOME}/{name}"), None)?;
            super::keep(&kept, &all).unwrap_or_else(|e| eprintln!("The list of towns could not be kept: {e}"));
            Ok(all.into())
        };
        let text = |name: &str| file(name).map(|b| String::from_utf8_lossy(&b).into_owned());
        let zip = file("cities500.zip")?;
        let towns = web::unzip(&zip).ok_or("the list of towns could not be unpacked")?;
        Ok(Towns::read(&String::from_utf8_lossy(&towns), &text("admin1CodesASCII.txt")?, &text("countryInfo.txt")?))
    }

    pub fn read(towns: &str, regions: &str, countries: &str) -> Towns {
        let named = |text: &str, key: usize, name: usize| -> std::collections::HashMap<String, String> {
            text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
                let cell: Vec<&str> = l.split('\t').collect();
                Some(((*cell.get(key)?).to_owned(), (*cell.get(name)?).to_owned()))
            }).collect()
        };
        let (regions, countries) = (named(regions, 0, 1), named(countries, 0, 4));
        let town = |line: &str| {
            let cell: Vec<&str> = line.split('\t').collect();
            let &[id, name, plain, also, north, east, _, _, country, _, region, _, _, _, people, ..] = &cell[..] else { return None };
            let people: u32 = people.parse().unwrap_or(0);
            let of = |all: &std::collections::HashMap<String, String>, key: &str| all.get(key).cloned().unwrap_or_default();
            Some(Town {
                id: id.parse().ok()?,
                name: if readable(name) { name } else { plain }.to_owned(),
                plain: plain.to_owned(),
                region: [region.to_owned(), of(&regions, &format!("{country}.{region}"))],
                country: [country.to_owned(), of(&countries, country)],
                at: [north.parse().ok()?, east.parse().ok()?],
                people,
                also: if people >= KNOWN { also.to_lowercase() } else { String::new() },
            })
        };
        Towns(towns.lines().filter_map(town).collect())
    }

    /// Towns that fit what somebody typed, such as "Boise", "boise, id" or "Cork, Ireland": those
    /// with exactly that name first, and then from the largest to the smallest.
    pub fn look_up(&self, words: &str, most: usize) -> Vec<&Town> {
        let words = words.to_lowercase();
        let mut parts = words.split(',').map(str::trim).filter(|p| !p.is_empty());
        let Some(name) = parts.next() else { return Vec::new() };
        let within: Vec<&str> = parts.collect();
        let place = |t: &Town, p: &str| {
            let is = |[code, name]: &[String; 2]| code.to_lowercase() == p || name.to_lowercase().starts_with(p);
            is(&t.region) || is(&t.country)
        };
        let mut found: Vec<(bool, &Town)> = self.0.iter().filter_map(|t| {
            let names = [t.name.to_lowercase(), t.plain.to_lowercase()];
            let exact = names.iter().any(|n| n == name) || t.also.split(',').any(|n| n == name);
            (exact || names.iter().any(|n| n.starts_with(name))).then_some((exact, t))
        }).filter(|(_, t)| within.iter().all(|p| place(t, p))).collect();
        found.sort_by_key(|(exact, t)| (!exact, std::cmp::Reverse(t.people), t.id));
        found.truncate(most);
        found.into_iter().map(|f| f.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn towns() -> Towns {
        let row = |id: u32, name: &str, plain: &str, also: &str, country: &str, region: &str, people: u32| format!("{id}\t{name}\t{plain}\t{also}\t43.6\t-116.2\tP\tPPL\t{country}\t\t{region}\t\t\t\t{people}\t\t800\tEtc/UTC\t2026-01-01\n");
        let all = [row(1, "Boise", "Boise", "", "US", "ID", 235_684), row(2, "Boise City", "Boise City", "", "US", "OK", 1_166), row(3, "Köln", "Koeln", "Cologne,Colonia", "DE", "07", 963_395), row(4, "Cork", "Cork", "", "IE", "04", 1_900), row(5, "Cork", "Cork", "", "US", "ID", 700)].concat();
        Towns::read(&all, "US.ID\tIdaho\tIdaho\t1\nUS.OK\tOklahoma\tOklahoma\t2\nIE.04\tCork\tCork\t3\n", "#ISO\tISO3\nUS\tUSA\t840\tUS\tUnited States\nDE\tDEU\t276\tGM\tGermany\nIE\tIRL\t372\tEI\tIreland\n")
    }

    #[test]
    fn a_town_is_found_by_its_name_its_state_and_its_name_in_english() {
        let all = towns();
        let ids = |words: &str| all.look_up(words, 9).iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids("boise"), [1, 2]);
        assert_eq!(ids("Boise, Oklahoma"), [2]);
        assert_eq!(ids(" boise ,id"), [1]);
        assert_eq!((ids("cologne"), ids("köln"), ids("Koeln, Germany")), (vec![3], vec![3], vec![3]));
        assert_eq!((ids("cork"), ids("cork, ireland")), (vec![4, 5], vec![4]));
        assert!(ids("").is_empty() && ids(", idaho").is_empty() && ids("nowhere").is_empty());
        let boise = all.look_up("boise", 1)[0];
        assert_eq!((boise.full(), boise.slug()), ("Boise, Idaho".into(), "boise-id".into()));
        assert_eq!((all.look_up("köln", 1)[0].full(), all.look_up("köln", 1)[0].slug()), ("Köln, Germany".into(), "koeln-de".into()));
    }

    #[test]
    fn names_come_in_letters_that_the_game_can_show() {
        for good in ["Vídeňská", "Ελλάδα", "Улица Ленина", "Đường Láng", "Kapiʻolani Boulevard", "Queen’s Road"] {
            assert!(readable(good), "{good}");
        }
        for bad in ["شارع عمان", "代官町通り", "ถนนสุขุมวิท", "Al Jazīrah al Ḩamrā’"] {
            assert!(!readable(bad), "{bad}");
        }
    }
}
