//! Whom the game has to thank for its maps and figures, from `config/sources.toml`. The menus have a page with them.

use std::sync::OnceLock;

use serde::Deserialize;

/// Something the game shows, who made it, on what terms, and the page on the web that says more.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub what: String,
    pub who: String,
    #[serde(default)]
    pub terms: String,
    pub link: String,
}

/// The sources for one part of the world.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    pub from: Vec<Source>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    part: Vec<Part>,
}

pub fn all() -> &'static [Part] {
    static ALL: OnceLock<File> = OnceLock::new();
    &ALL.get_or_init(|| toml::from_str(include_str!("../config/sources.toml")).expect("config/sources.toml is valid")).part
}

/// Whoever the `credit` of a map names and this list does not. The maps on screen name nobody, so there should be none.
#[cfg(test)]
pub(crate) fn missing(credit: &str) -> Vec<&str> {
    let names = credit.trim_start_matches("Map: ").split(", ").map(|n| n.split(" (").next().unwrap_or(n));
    names.filter(|n| !all().iter().flat_map(|p| &p.from).any(|s| s.who.contains(n))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::map::SiteMap;

    #[test]
    fn everybody_that_a_map_names_is_on_the_list() {
        assert_eq!(missing("Map: OpenStreetMap contributors (ODbL), Nobody At All"), ["Nobody At All"]);
        let mut named = 0;
        for place in std::fs::read_dir("assets/sites").unwrap().flatten() {
            let text = std::fs::read_to_string(place.path().join("map.json")).unwrap();
            let map: SiteMap = serde_json::from_str(&text).unwrap();
            if !map.credit.is_empty() {
                named += 1;
                assert!(missing(&map.credit).is_empty(), "{}: {:?}", place.path().display(), missing(&map.credit));
            }
        }
        assert!(named > 0, "New Lynn's map names its sources");
    }

    #[test]
    fn every_source_has_a_page_to_read_more() {
        for s in all().iter().flat_map(|p| &p.from) {
            assert!(!s.what.is_empty() && !s.who.is_empty() && s.link.starts_with("https://"), "{s:?}");
        }
        // Its license asks for these three.
        let map = &all()[0].from[0];
        assert!(map.who.contains("OpenStreetMap") && map.who.contains("openstreetmap.org/copyright") && map.terms == "Open Database License", "{map:?}");
    }
}
