//! What is known about a city before the game starts, and the settings that hold for all of them.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::Project;
use crate::config::NS;
use crate::site::map::{Point, inside};
use crate::site::saved::{Kept, once};

macro_rules! table {
    ($name:ident { $($field:ident: $t:ty),* $(,)? }) => {
        #[derive(Clone, Debug, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $(pub $field: $t),* }
    };
}

table!(Travel { detour: f64, speed: f64, start: f64, reach: f64, household_trips: f64, job_trips: f64, shop_trips: f64, nearby: f64, per_lane: f64, queue: f64, queue_power: f64, worst: f64 });
table!(Growth { usual: f64, fades: f64 });
table!(Shopping { patience: [f64; NS], at_work: f64, floor_per_job: f64 });
table!(Homes { slump: f64, needs_room: f64, per_km2: f64, most: f64, appeal_queue: f64, appeal_services: f64 });
table!(Services { catch_up: f64, nearby: f64 });
table!(Zoning { tight: f64, grant: f64, usual: f64, strain: f64 });
table!(Lots { sold: f64 });
table!(Neighbors { queue: f64, crowding: f64 });
table!(Settings { travel: Travel, growth: Growth, shopping: Shopping, homes: Homes, services: Services, zoning: Zoning, lots: Lots, project: Neighbors });

impl Settings {
    pub fn usual() -> &'static Settings {
        static SET: OnceLock<Settings> = OnceLock::new();
        SET.get_or_init(|| toml::from_str(include_str!("../../config/city.toml")).expect("config/city.toml is valid"))
    }

    /// Minutes by car between two points, in kilometres, on empty roads.
    pub fn minutes(&self, a: [f64; 2], b: [f64; 2]) -> f64 {
        self.travel.start + 60.0 * self.travel.detour * far(a, b) / self.travel.speed
    }

    /// Driving time next to an empty road.
    pub fn queue(&self, cars: f64, lanes: f64) -> f64 {
        (1.0 + self.travel.queue * (cars / (lanes.max(1.0) * self.travel.per_lane)).powf(self.travel.queue_power)).min(self.travel.worst)
    }

    /// How a city that begins by growing at `rate` a year has grown after some years: its size next
    /// to the start, and what it grows by in a year by then.
    pub fn grown(&self, rate: f64, years: f64) -> (f64, f64) {
        let usual = rate.min(self.growth.usual);
        let (extra, left) = (rate - usual, (-years / self.growth.fades).exp());
        ((1.0 + usual).powf(years) * (extra * self.growth.fades * (1.0 - left)).exp(), usual + extra * left)
    }

    /// Cars a day that a project brings.
    pub fn trips(&self, p: &Project) -> f64 {
        self.travel.household_trips * p.households + self.travel.shop_trips * p.shops / 1000.0
    }
}

fn far(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A neighborhood as the government counted it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    /// The neighborhood's code in the census.
    pub id: String,
    /// Kilometres east and north of the middle of the city.
    pub at: [f64; 2],
    /// Within the city, or near enough to share its shops and jobs.
    pub inside: bool,
    pub km2: f64,
    pub people: f64,
    pub homes: f64,
    pub lived_in: f64,
    /// Median household income a year, in the city's own currency. The simulation only compares
    /// neighborhoods of one city with each other.
    pub income: f64,
    /// People who live here and have a job somewhere.
    pub workers: f64,
    /// Jobs in the game's eight trades.
    pub jobs: [f64; NS],
    pub all_jobs: f64,
    /// Jobs in schools, health and public offices.
    pub services: f64,
    /// Cars a day and lanes of the busiest road nearby.
    pub cars: f64,
    pub lanes: f64,
    /// Empty for neighborhoods outside the city.
    pub outline: Vec<Point>,
}

impl Zone {
    pub fn people_per_home(&self) -> f64 {
        if self.lived_in > 0.0 { self.people / self.lived_in } else { 0.0 }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Land {
    Acres,
    Hectares,
}

impl Land {
    /// "1.24 acres"
    pub fn of(self, hectares: f64) -> String {
        match self {
            Land::Acres => format!("{:.2} acres", hectares / 0.404686),
            Land::Hectares => format!("{hectares:.2} hectares"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LotUse {
    Homes,
    Shops,
}

/// An empty lot from the city's own parcel map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lot {
    pub id: String,
    pub key: u64,
    pub used_for: LotUse,
    pub hectares: f64,
    pub at: [f64; 2],
    pub zone: usize,
    /// Its edge, in metres from `at`.
    pub ring: Vec<Point>,
    /// Streets nearby, by name.
    pub streets: Vec<(String, Vec<Point>)>,
    /// Month in which somebody took it.
    pub taken: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CityData {
    pub name: String,
    /// The place's code in its country's census.
    pub code: String,
    /// What incomes are counted in, as people there write it.
    pub currency: String,
    /// The unit land is sold in there.
    pub land: Land,
    /// Do cars keep to the left there?
    #[serde(default)]
    pub drive_left: bool,
    /// Whom to thank for the figures.
    pub credit: String,
    /// Latitude and longitude of the middle.
    pub middle: [f64; 2],
    pub jobs_growth: f64,
    pub homes_growth: f64,
    /// Where a town ends. Some of its land is in neighborhoods that are mostly outside it, and those
    /// are not counted as part of the city. Only the map uses this.
    #[serde(default)]
    pub limits: Vec<Vec<Point>>,
    pub zones: Vec<Zone>,
    /// Neighborhoods whose trips share the same roads, and how much of them.
    #[serde(skip)]
    pub(super) near: Vec<Vec<(u32, f64)>>,
    /// Neighborhoods that share schools and clinics.
    #[serde(skip)]
    pub(super) served: Vec<Vec<(u32, f64)>>,
    /// What draws the people of each neighborhood to all the shops there are, by trade.
    #[serde(skip)]
    pub(super) pull: Vec<[f64; NS]>,
    /// Jobs by trade in the whole city.
    #[serde(skip)]
    pub(super) mix: [f64; NS],
    #[serde(skip)]
    pub(super) spending: f64,
}

/// The figures of a city in a saved game, which are kept as they were when that game began.
pub(super) fn frozen<'a, D: Deserializer<'a>>(d: D) -> Result<&'static CityData, D::Error> {
    static KEPT: Kept<CityData> = Mutex::new(Vec::new());
    once(&KEPT, Value::deserialize(d)?, |saved| CityData::work_out(serde_json::from_value(saved).map_err(|e| e.to_string())?)).map_err(D::Error::custom)
}

/// Cities built into the game, from the smallest place to the largest. Add one with `tools/make_city.py`.
const BUILT_IN: [(&str, &str); 6] = [
    ("pea-ridge-ar", include_str!("../../data/cities/pea-ridge-ar.json")),
    ("leland-nc", include_str!("../../data/cities/leland-nc.json")),
    ("palm-coast-fl", include_str!("../../data/cities/palm-coast-fl.json")),
    ("chesapeake-va", include_str!("../../data/cities/chesapeake-va.json")),
    ("durham-nc", include_str!("../../data/cities/durham-nc.json")),
    ("auckland-nz", include_str!("../../data/cities/auckland-nz.json")),
];

impl CityData {
    /// The file and the name of every city that comes with the game.
    pub fn all() -> &'static [(&'static str, String)] {
        #[derive(Deserialize)]
        struct Name {
            name: String,
        }
        static ALL: OnceLock<Vec<(&str, String)>> = OnceLock::new();
        ALL.get_or_init(|| BUILT_IN.iter().map(|(slug, text)| (*slug, serde_json::from_str::<Name>(text).expect("the city files are valid").name)).collect())
    }

    /// Is it south of the equator, where the midday sun stands in the north?
    pub fn southern(&self) -> bool {
        self.middle[0] < 0.0
    }

    /// A city that comes with the game, or one that was made from live data.
    pub fn named(slug: &str) -> Option<&'static CityData> {
        static OPEN: Mutex<Vec<(&str, &CityData)>> = Mutex::new(Vec::new());
        let Some((name, text)) = BUILT_IN.iter().find(|c| c.0 == slug) else { return crate::live::named(slug).map(|f| &f.data) };
        let mut open = OPEN.lock().unwrap();
        if let Some(c) = open.iter().find(|c| c.0 == slug) {
            return Some(c.1);
        }
        let city: &'static CityData = Box::leak(Box::new(CityData::read(text).expect("the city files are valid")));
        open.push((name, city));
        Some(city)
    }

    /// A city from the text of a file.
    pub fn read(text: &str) -> Result<CityData, String> {
        CityData::work_out(serde_json::from_str(text).map_err(|e| e.to_string())?)
    }

    /// Fill in what follows from the figures.
    fn work_out(mut c: CityData) -> Result<CityData, String> {
        if c.zones.is_empty() {
            return Err("a city needs neighborhoods".into());
        }
        let set = Settings::usual();
        let within = |km: f64| -> Vec<Vec<(u32, f64)>> {
            let one = |a: &Zone| c.zones.iter().enumerate().map(|(j, b)| (j as u32, (-far(a.at, b.at) / km).exp())).filter(|n| n.1 > 0.1).collect();
            c.zones.iter().map(one).collect()
        };
        (c.near, c.served) = (within(set.travel.nearby), within(set.services.nearby));
        c.pull = c
            .zones
            .iter()
            .map(|a| {
                let mut all = [0.0; NS];
                for b in c.zones.iter().filter(|b| far(a.at, b.at) < set.travel.reach) {
                    let minutes = set.minutes(a.at, b.at);
                    for s in 0..NS {
                        all[s] += b.jobs[s] * (-minutes / set.shopping.patience[s]).exp();
                    }
                }
                all
            })
            .collect();
        c.mix = std::array::from_fn(|s| c.zones.iter().map(|z| z.jobs[s]).sum());
        c.spending = c.zones.iter().map(|z| z.lived_in * z.income).sum();
        Ok(c)
    }

    /// Kilometres from the middle of the city.
    pub fn local(&self, [north, east]: [f64; 2]) -> [f64; 2] {
        [(east - self.middle[1]) * 111.32 * self.middle[0].to_radians().cos(), (north - self.middle[0]) * 110.95]
    }

    pub fn zone_at(&self, at: [f64; 2]) -> usize {
        let p = [at[0] as f32, at[1] as f32];
        let nearest = || (0..self.zones.len()).min_by(|&a, &b| far(self.zones[a].at, at).total_cmp(&far(self.zones[b].at, at))).unwrap();
        self.zones.iter().position(|z| z.outline.len() > 2 && inside(p, &z.outline)).unwrap_or_else(nearest)
    }

    /// Empty lots from the list that `tools/make_city.py --lots` writes.
    pub fn lots(&self, file: &Path) -> Result<Vec<Lot>, String> {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        text.lines().skip(1).map(|line| self.lot(line).ok_or_else(|| format!("{}: cannot read \"{}\". The list may be from an older version; the README says how to make a new one.", file.display(), line.chars().take(60).collect::<String>()))).collect()
    }

    pub(crate) fn lot(&self, line: &str) -> Option<Lot> {
        let cell: Vec<&str> = line.trim().split(',').collect();
        let &[id, used_for, hectares, x, y, ring, streets] = &cell[..] else { return None };
        let used_for = match used_for {
            "homes" => LotUse::Homes,
            "shops" => LotUse::Shops,
            _ => return None,
        };
        let at = [x.parse().ok()?, y.parse().ok()?];
        let line = |text: &str| -> Option<Vec<Point>> {
            let all: Vec<f32> = text.split(' ').map(|n| n.parse().ok()).collect::<Option<_>>()?;
            Some(all.chunks_exact(2).map(|p| [p[0], p[1]]).collect())
        };
        let streets = streets.split('|').filter(|s| !s.is_empty()).map(|s| s.split_once(':').and_then(|(name, l)| Some((name.to_owned(), line(l)?)))).collect::<Option<_>>()?;
        // FNV-1a: the same lot always has the same luck.
        let key = id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
        Some(Lot { id: id.to_owned(), key, used_for, hectares: hectares.parse().ok()?, at, zone: self.zone_at(at), ring: line(ring)?, streets, taken: None })
    }
}
