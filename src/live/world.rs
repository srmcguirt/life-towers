//! A town anywhere in the world, from what satellites and map makers see: how many people live on each
//! square kilometre, every building and business, and where the town ends.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::OnceLock;

use serde::Deserialize;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;

use super::census::cells;
use super::names::Town;
use super::shape::{self, Flat, Near, Spot, far, simple};
use super::{AROUND, Abroad, Local, MOST, Say, Sheet, Source, Sure, web};
use crate::city::{Land, Zone};
use crate::config::NS;
use crate::site::map::{Point, area, inside};
use crate::site::overture::{Atlas, Bounds, Feature, Layer, Shape};

/// People on each square kilometre, by country and year.
const PEOPLE: &str = "https://data.worldpop.org/GIS/Population/Global_2015_2030/R2025A";
/// People in a neighborhood, about as many as in one of the US census.
const EACH: f64 = 1700.0;
/// Fineness with which buildings are counted, in kilometres.
const FINE: f64 = 0.125;
/// How far a town can go on from its middle, in kilometres.
const REACH: f64 = 45.0;
/// Size of the squares outside the town, in kilometres.
const BLOCK: f64 = 2.5;
/// A town larger than this many square kilometres is not divided by its buildings, only by its people.
const LARGE: f64 = 9000.0;
/// The kinds of work, those of the game's eight trades first and in their order.
const KINDS: [&str; 11] = ["shops", "tech", "finance", "cafes", "freight", "clinics", "consulting", "property", "schools", "offices", "other"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kind {
    trade: String,
    jobs: f64,
    kinds: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Usual {
    trust: f64,
    most: f64,
    #[serde(flatten)]
    of_100: HashMap<String, f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Traffic {
    trunk: [f64; 2],
    primary: [f64; 2],
    secondary: [f64; 2],
    tertiary: [f64; 2],
    other: [f64; 2],
    near: f64,
    wealth: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Homes {
    empty: f64,
    income: f64,
    incomes: [f64; 2],
}

#[derive(Debug, Deserialize)]
pub(super) struct Guesses {
    places: Vec<Kind>,
    usual: Usual,
    traffic: Traffic,
    homes: Homes,
}

impl Guesses {
    fn usual() -> &'static Guesses {
        static ALL: OnceLock<Guesses> = OnceLock::new();
        ALL.get_or_init(|| toml::from_str(super::CONFIG).expect("config/live.toml is valid"))
    }

    /// What kind of work a business on the map gives, as its place in [`KINDS`], and to how many people.
    fn work(&self, kind: &str) -> Option<(usize, f64)> {
        let k = self.places.iter().find(|p| p.kinds.iter().any(|k| fits(k, kind)))?;
        Some((KINDS.iter().position(|n| *n == k.trade)?, k.jobs))
    }
}

/// Does a word fit a pattern in which * stands for any letters?
fn fits(pattern: &str, word: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == word,
        Some((start, rest)) => word.strip_prefix(start).is_some_and(|left| rest.is_empty() || (0..=left.len()).any(|k| left.is_char_boundary(k) && fits(rest, &left[k..]))),
    }
}

/// A line of `data/countries.csv`, which `tools/make_countries.py` makes.
#[derive(Clone, Debug)]
pub(super) struct Country {
    code3: String,
    money: String,
    /// How much of its money makes a US dollar.
    rate: f64,
    left: bool,
    land: Land,
    household: f64,
    /// What a household in the middle has a year, in US dollars.
    income: f64,
    level: f64,
    working: f64,
    tax: f64,
}

impl Country {
    pub fn named(code: &str) -> Option<Country> {
        let line = include_str!("../../data/countries.csv").lines().find(|l| l.starts_with(&format!("{code},")))?;
        let c: Vec<&str> = cells(line).collect();
        let n = |k: usize| c.get(k)?.parse::<f64>().ok();
        Some(Country {
            code3: c.get(1)?.to_string(),
            money: c.get(3)?.to_string(),
            rate: n(4)?,
            left: n(5)? > 0.0,
            land: if *c.get(6)? == "acres" { Land::Acres } else { Land::Hectares },
            household: n(7)?,
            income: n(8)?,
            level: n(10)?,
            working: n(11)?,
            tax: n(12)?,
        })
    }
}

/// How many people live in each square of a map.
#[derive(Clone, Debug, Default)]
pub(super) struct People {
    west: f64,
    north: f64,
    step: f64,
    all: HashMap<[i32; 2], f64>,
}

impl People {
    /// The squares of a country's map that touch the bounds.
    fn read(tif: &[u8], b: Bounds) -> Result<People, String> {
        let bad = |e: tiff::TiffError| format!("the map of people cannot be read: {e}");
        let mut d = Decoder::new(Cursor::new(tif)).map_err(bad)?;
        let scale = d.get_tag_f64_vec(Tag::ModelPixelScaleTag).map_err(bad)?;
        let tie = d.get_tag_f64_vec(Tag::ModelTiepointTag).map_err(bad)?;
        let (&[step, ..], &[_, _, _, west, north, ..]) = (&scale[..], &tie[..]) else { return Err("the map of people says not where it is".into()) };
        let mut out = People { west, north, step, all: HashMap::new() };
        let ((wide, high), (w, h)) = (d.dimensions().map_err(bad)?, d.chunk_dimensions());
        let across = wide.div_ceil(w);
        let [low, top] = [out.square([b[0], b[3]]), out.square([b[2], b[1]])];
        for k in 0..across * high.div_ceil(h) {
            let at = [(k % across * w) as i32, (k / across * h) as i32];
            if at[0] > top[0] || at[1] > top[1] || at[0] + (w as i32) <= low[0] || at[1] + (h as i32) <= low[1] {
                continue;
            }
            let DecodingResult::F32(v) = d.read_chunk(k).map_err(bad)? else { return Err("the map of people has changed".into()) };
            let across = d.chunk_data_dimensions(k).0 as usize;
            for (i, n) in v.iter().enumerate().filter(|(_, n)| **n > 0.0) {
                let s = [at[0] + (i % across) as i32, at[1] + (i / across) as i32];
                if s[0] >= low[0] && s[0] <= top[0] && s[1] >= low[1] && s[1] <= top[1] {
                    out.all.insert(s, *n as f64);
                }
            }
        }
        Ok(out)
    }

    fn square(&self, [east, north]: [f64; 2]) -> [i32; 2] {
        [((east - self.west) / self.step).floor() as i32, ((self.north - north) / self.step).floor() as i32]
    }

    fn middle(&self, s: [i32; 2]) -> [f64; 2] {
        [self.west + (s[0] as f64 + 0.5) * self.step, self.north - (s[1] as f64 + 0.5) * self.step]
    }

    /// Everybody within some outlines.
    fn within(&self, rings: &[Vec<Point>], flat: Flat) -> f64 {
        let mut all: Vec<(&[i32; 2], &f64)> = self.all.iter().collect();
        all.sort_unstable_by_key(|a| *a.0);
        all.into_iter().filter(|(s, _)| contains(rings, flat.local(self.middle(**s)))).map(|p| *p.1).sum()
    }
}

fn contains(rings: &[Vec<Point>], at: [f64; 2]) -> bool {
    rings.iter().filter(|r| inside([at[0] as f32, at[1] as f32], r)).count() % 2 == 1
}

/// A building as far as it says where people live.
#[derive(Clone, Copy, Debug)]
pub(super) struct Built {
    at: [f64; 2],
    /// Square metres of floor to live on.
    floor: f64,
}

/// Everything that was found about a town, before it becomes a city.
#[derive(Clone, Debug, Default)]
pub(super) struct Raw {
    /// Where the town ends, in longitude and latitude.
    border: Vec<Vec<[f64; 2]>>,
    now: People,
    then: People,
    years: f64,
    built: Vec<Built>,
    /// Businesses: where, what kind of [`KINDS`], and people who usually work in one.
    work: Vec<([f64; 2], usize, f64)>,
    /// Main roads, with their cars and lanes.
    roads: Vec<([f64; 2], [f64; 2])>,
}

/// What a household in the middle has a year in the United States.
pub(super) fn usual_income() -> f64 {
    Country::named("US").expect("the list of countries has the United States").income
}

fn centre(f: &Feature) -> Option<[f64; 2]> {
    match &f.shape {
        Shape::Point(p) => Some(*p),
        Shape::Area(r) => r.first().and_then(|r| Some([(r.first()?[0] + r.get(2)?[0]) / 2.0, (r.first()?[1] + r.get(2)?[1]) / 2.0])),
        Shape::Line(_) => None,
    }
}

fn built(f: &Feature) -> Option<Built> {
    let Shape::Area(r) = &f.shape else { return None };
    let (a, b) = (r.first()?.first()?, r.first()?.get(2)?);
    let at = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    // A house rarely stands square to the map, so it fills only part of the rectangle around it.
    let m2 = 0.7 * (b[0] - a[0]) * 111_320.0 * at[1].to_radians().cos() * (b[1] - a[1]) * 110_950.0;
    let floors = f.floors.or(f.height.map(|h| h / 3.2)).unwrap_or(if m2 > 400.0 { 2.5 } else { 1.5 }).clamp(1.0, 60.0);
    let lives = match (f.group.as_str(), f.class.as_str()) {
        ("" | "residential", c) => !matches!(c, "garage" | "garages" | "shed" | "carport" | "roof" | "greenhouse"),
        _ => false,
    };
    // Nobody knows what most buildings are for. The large ones are rarely homes.
    (lives && m2 > 25.0 && (f.group == "residential" || m2 < 2500.0 || floors > 3.0)).then_some(Built { at, floor: m2 * floors })
}

/// Where a town ends. The map has many areas that contain it, from the parish to the country, so the one
/// with its name and about as many people is taken.
fn border(all: &[Feature], t: &Town, people: &People) -> Option<Vec<Vec<[f64; 2]>>> {
    let flat = Flat { middle: t.at };
    let mut areas: Vec<(&Feature, Vec<Vec<[f64; 2]>>)> = Vec::new();
    for f in all.iter().filter(|f| f.class == "land" && matches!(f.group.as_str(), "locality" | "localadmin" | "borough" | "county" | "region" | "macrocounty")) {
        let Shape::Area(rings) = &f.shape else { continue };
        // The parts of one area come one after another.
        match areas.last_mut() {
            Some((g, parts)) if g.name == f.name && g.group == f.group => parts.extend(rings.iter().cloned()),
            _ => areas.push((f, rings.clone())),
        }
    }
    let known = |n: &str| [&t.name, &t.plain].iter().any(|t| t.eq_ignore_ascii_case(n) || n.to_lowercase() == t.to_lowercase());
    let score = |(f, rings): &(&Feature, Vec<Vec<[f64; 2]>>)| {
        let rings: Vec<Vec<Point>> = rings.iter().map(|r| flat.ring(r)).collect();
        // One that goes on beyond the horizon is not a town but a county or a whole country.
        let home = rings.iter().find(|r| inside([0.0; 2], r))?;
        if home.iter().any(|p| p[0].hypot(p[1]) > 1.2 * REACH as f32) {
            return None;
        }
        let live = people.within(&rings, flat);
        // How many times too large or too small it is.
        let off = if t.people > 0 { (live.max(1.0) / t.people as f64).ln().abs() } else { 0.0 };
        let named = f.name.as_deref().is_some_and(known);
        (live > 0.0 && off < if named { 1.6 } else { 0.9 }).then_some(off + if named { 0.0 } else { 1.0 })
    };
    let scores: Vec<Option<f64>> = areas.iter().map(score).collect();
    let best = (0..areas.len()).filter(|&k| scores[k].is_some()).min_by(|&a, &b| scores[a].unwrap().total_cmp(&scores[b].unwrap()))?;
    Some(areas.swap_remove(best).1)
}

/// A circle that holds as many people as the town has, where no map says where it ends.
fn circle(t: &Town, people: &People) -> Vec<Vec<[f64; 2]>> {
    let flat = Flat { middle: t.at };
    let mut near: Vec<(f64, f64)> = people.all.iter().map(|(s, n)| (far(flat.local(people.middle(*s)), [0.0; 2]), *n)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut left = t.people.max(500) as f64;
    let reach = near.iter().find(|n| { left -= n.1; left <= 0.0 }).map_or(30.0, |n| n.0).clamp(1.5, 30.0);
    vec![(0..=48).map(|k| { let a = std::f64::consts::TAU * k as f64 / 48.0; flat.back([reach * a.cos(), reach * a.sin()]) }).collect()]
}

pub(super) fn town(web: &ureq::Agent, atlas: &Atlas, t: &Town, this: u32, say: Say) -> Result<(Sheet, Local, Vec<Source>), String> {
    let country = Country::named(&t.country[0]).ok_or("the game knows too little about that country")?;
    let guesses = Guesses::usual();
    say("Counting the people on each square kilometer");
    let flat = Flat { middle: t.at };
    let wide = flat.bounds([-REACH; 2], [REACH; 2]);
    let (year, before) = (this.clamp(2025, 2030) - (this > 2025) as u32, 2015);
    let map = |year: u32| {
        let (code, low) = (&country.code3, country.code3.to_lowercase());
        let url = format!("{PEOPLE}/{year}/{code}/v1/1km_ua/constrained/{low}_pop_{year}_CN_1km_R2025A_UA_v1.tif");
        People::read(&web::get(web, &url, None)?, wide)
    };
    let (now, then) = std::thread::scope(|s| {
        let then = s.spawn(|| map(before));
        (map(year), then.join().unwrap_or_else(|_| Err("the download broke off".into())))
    });
    let (now, then) = (now?, then?);

    say("Finding out where the town ends");
    let point = [t.at[1], t.at[0], t.at[1], t.at[0]];
    let areas = atlas.read(Layer { kind: "divisions/division_area", class: "class", names: true, shapes: true }, &[point])?;
    let found = border(&areas, t, &now);
    let drawn = found.is_some();
    let border = found.unwrap_or_else(|| circle(t, &now));

    say("Reading its buildings, businesses and roads");
    let rings: Vec<Vec<Point>> = border.iter().map(|r| flat.ring(r)).collect();
    let [low, high] = shape::around(rings.iter().flatten());
    let near = flat.bounds(low.map(|v| v - 1.0), high.map(|v| v + 1.0));
    let far_off = flat.bounds(low.map(|v| v - AROUND), high.map(|v| v + AROUND));
    let large = (high[0] - low[0]) * (high[1] - low[1]) > LARGE;
    let layer = |kind: &'static str, class: &'static str| Layer { kind, class, names: false, shapes: false };
    let (buildings, work, roads) = std::thread::scope(|s| {
        let buildings = s.spawn(|| if large { Ok(Vec::new()) } else { atlas.read_as(layer("buildings/building", "class"), &[near], |f| built(&f)) });
        let work = s.spawn(|| atlas.read_as(layer("places/place", "basic_category"), &[far_off], |f| {
            if f.sure.is_some_and(|s| s < 0.4) {
                return None;
            }
            let (work, jobs) = guesses.work(&f.class)?;
            Some((centre(&f)?, work, jobs))
        }));
        let roads = s.spawn(|| atlas.read_as(layer("transportation/segment", "class"), &[far_off], |f| {
            let t = &guesses.traffic;
            let kind = match f.class.as_str() { "trunk" => t.trunk, "primary" => t.primary, "secondary" => t.secondary, "tertiary" => t.tertiary, _ => return None };
            Some((centre(&f)?, kind))
        }));
        let gone = || "the download broke off".to_owned();
        (buildings.join().unwrap_or_else(|_| Err(gone())), work.join().unwrap_or_else(|_| Err(gone())), roads.join().unwrap_or_else(|_| Err(gone())))
    });
    let raw = Raw { border, now, then, years: (year - before) as f64, built: buildings?, work: work?, roads: roads? };

    say("Dividing it into neighborhoods");
    let sheet = make(&raw, t, &country)?;
    let local = Local { home: 0.0, tax: 0.0, wages: 1.0, people: super::whole(&sheet.zones, |z| z.people), abroad: Some(Abroad { income: country.income, level: country.level, tax: country.tax, rate: country.rate, money: country.money.clone() }) };
    let map = format!("Overture Maps, {}", &atlas.release[..10.min(atlas.release.len())]);
    let from = vec![
        if drawn { Source::new("Where the town ends", &map, Sure::Mapped) } else { Source::new("Where the town ends", "No map says so: a circle with as many people as the town has", Sure::Guess) },
        Source::new("People", &format!("WorldPop, {year}, by the square kilometer"), Sure::Mapped),
        Source::new("Businesses", &map, Sure::Mapped),
        Source::new("Jobs", "Everybody of working age who has a job, shared out among the businesses", Sure::Guess),
        Source::new("Incomes", "World Bank, for the whole country. Neighborhoods differ by the size of their homes", Sure::Guess),
        Source::new("Traffic", "What is usual on roads of the same class", Sure::Guess),
    ];
    Ok((sheet, local, from))
}

/// Turn what was found into a city's file.
fn make(raw: &Raw, t: &Town, country: &Country) -> Result<Sheet, String> {
    let guesses = Guesses::usual();
    let middle = t.at.map(|v| (v * 1e5).round() / 1e5);
    let flat = Flat { middle };
    let rings: Vec<Vec<Point>> = raw.border.iter().map(|r| flat.ring(r)).filter(|r| r.len() > 2 && area(r).abs() > 0.01).collect();
    let [low, high] = shape::around(rings.iter().flatten());
    // A border along a coast can have more points than anybody needs.
    let wide = (high[0] - low[0]).max(high[1] - low[1]) as f32;
    let rings: Vec<Vec<Point>> = rings.iter().map(|r| simple(r, wide / 2000.0)).collect();

    // Where people sleep: in the buildings of their square, or all over it where none is known.
    let mut floors: HashMap<[i32; 2], HashMap<[i32; 2], [f64; 3]>> = HashMap::new();
    for b in &raw.built {
        let at = flat.local(b.at);
        let cell = floors.entry(raw.now.square(b.at)).or_default().entry(at.map(|v| (v / FINE).floor() as i32)).or_default();
        cell[0] += b.floor;
        cell[1] += b.floor * at[0];
        cell[2] += b.floor * at[1];
    }
    let mut squares: Vec<([i32; 2], f64)> = raw.now.all.iter().map(|(s, n)| (*s, *n)).collect();
    squares.sort_unstable_by_key(|s| s.0);
    // Where, how many people, and on how much floor.
    let mut living: Vec<([f64; 2], f64, f64)> = Vec::new();
    let mut outside: HashMap<[i32; 2], [f64; 3]> = HashMap::new();
    let mut add = |at: [f64; 2], n: f64, floor: f64| {
        if contains(&rings, at) {
            living.push((at, n, floor));
        } else if (0..2).all(|k| at[k] > low[k] - AROUND && at[k] < high[k] + AROUND) {
            let o = outside.entry(at.map(|v| (v / BLOCK).floor() as i32)).or_default();
            *o = [o[0] + n, o[1] + n * at[0], o[2] + n * at[1]];
        }
    };
    for (s, n) in squares {
        match floors.get(&s) {
            Some(cells) => {
                let mut cells: Vec<([i32; 2], [f64; 3])> = cells.iter().map(|(k, c)| (*k, *c)).collect();
                cells.sort_unstable_by_key(|c| c.0);
                let all: f64 = cells.iter().map(|c| c.1[0]).sum();
                cells.iter().for_each(|(_, c)| add([c[1] / c[0], c[2] / c[0]], n * c[0] / all, c[0]));
            }
            None => {
                let at = flat.local(raw.now.middle(s));
                let half = raw.now.step * 110.95 / 4.0;
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    add([at[0] + x * half * middle[0].to_radians().cos(), at[1] + y * half], n / 4.0, 0.0);
                }
            }
        }
    }
    let people: f64 = living.iter().map(|l| l.1).sum();
    if people < 200.0 {
        return Err("hardly anybody lives there".into());
    }

    let n = ((people / EACH) as usize).clamp(3, MOST);
    let spots: Vec<Spot> = living.iter().map(|l| Spot { at: l.0, weight: l.1 }).collect();
    let (of, middles) = shape::divide(&spots, n.min(spots.len()));
    let mut outlines = shape::split(&rings, &middles);
    let blank = |at: [f64; 2], inside: bool| Zone { id: String::new(), at, inside, km2: 0.0, people: 0.0, homes: 0.0, lived_in: 0.0, income: 0.0, workers: 0.0, jobs: [0.0; NS], all_jobs: 0.0, services: 0.0, cars: 0.0, lanes: 2.0, outline: Vec::new() };
    let mut zones: Vec<Zone> = middles.iter().map(|&m| blank(m, true)).collect();
    let mut floor = vec![0.0; zones.len()];
    for (l, &k) in living.iter().zip(&of) {
        zones[k].people += l.1;
        floor[k] += l.2;
    }
    let mine = Near::new(&middles);
    let close = |o: &[f64; 3]| { let at = [o[1] / o[0], o[2] / o[0]]; o[0] >= 20.0 && far(middles[mine.nearest(at)], at) < AROUND };
    let mut blocks: Vec<([i32; 2], [f64; 3])> = outside.into_iter().filter(|(_, o)| close(o)).collect();
    blocks.sort_unstable_by_key(|b| b.0);
    for (_, o) in &blocks {
        zones.push(Zone { people: o[0], km2: BLOCK * BLOCK, ..blank([o[1] / o[0], o[2] / o[0]], false) });
    }
    for (k, z) in zones.iter_mut().enumerate().take(middles.len()) {
        z.outline = std::mem::take(&mut outlines[k]);
        z.km2 = area(&z.outline).abs() as f64;
    }

    // Everybody around who works has a job here somewhere, most of them in the businesses on the map.
    let everybody: f64 = zones.iter().map(|z| z.people).sum();
    let near = Near::new(&zones.iter().map(|z| z.at).collect::<Vec<_>>());
    let mut found = vec![[0.0; KINDS.len()]; zones.len()];
    for (at, kind, jobs) in &raw.work {
        let at = flat.local(*at);
        let k = if contains(&rings, at) { mine.nearest(at) } else { near.nearest(at) };
        if zones[k].inside || far(zones[k].at, at) < BLOCK {
            found[k][*kind] += jobs;
        }
    }
    let on_map: [f64; KINDS.len()] = std::array::from_fn(|t| found.iter().map(|f| f[t]).sum());
    let all: f64 = on_map.iter().sum::<f64>().max(1.0);
    let trust = guesses.usual.trust;
    let mix = KINDS.map(|t| guesses.usual.of_100[t]);
    let mix: [f64; KINDS.len()] = std::array::from_fn(|t| (on_map[t] / all).max(1e-3).powf(trust) * mix[t].powf(1.0 - trust));
    for t in 0..KINDS.len() {
        let jobs = everybody * country.working * mix[t] / mix.iter().sum::<f64>();
        let each = (jobs / on_map[t].max(1e-9)).min(guesses.usual.most);
        let rest = (jobs - each * on_map[t]) / everybody;
        for (z, f) in zones.iter_mut().zip(&found) {
            let jobs = f[t] * each + z.people * rest;
            z.all_jobs += jobs;
            if t < NS {
                z.jobs[t] = jobs;
            }
            // Clinics are a trade and a service.
            if matches!(KINDS[t], "clinics" | "schools" | "offices") {
                z.services += jobs;
            }
        }
    }

    let roads = Near::new(&raw.roads.iter().map(|r| flat.local(r.0)).collect::<Vec<_>>());
    let fewer = (country.income / usual_income()).powf(guesses.traffic.wealth).min(1.0);
    let usual = floor.iter().sum::<f64>() / people;
    for (k, z) in zones.iter_mut().enumerate() {
        z.lived_in = z.people / country.household;
        z.homes = z.lived_in / (1.0 - guesses.homes.empty);
        z.workers = z.people * country.working;
        let more = floor.get(k).filter(|f| **f > 0.0 && z.people > 0.0).map_or(1.0, |f| (f / z.people / usual).powf(guesses.homes.income).clamp(guesses.homes.incomes[0], guesses.homes.incomes[1]));
        z.income = country.income * country.rate * more;
        let reach = guesses.traffic.near.max(0.6 * z.km2.sqrt());
        let road = roads.within(z.at, reach).map(|r| raw.roads[r].1).max_by(|a, b| a[0].total_cmp(&b[0])).unwrap_or(guesses.traffic.other);
        (z.cars, z.lanes) = ((road[0] * fewer).round(), road[1]);
        tidy(z, k);
    }
    // Towns shrink and grow, but nobody can tell the next ten years from the last ten this well.
    let all = |p: &People| p.within(&rings, flat);
    let growth = ((all(&raw.now) / all(&raw.then).max(1.0)).powf(1.0 / raw.years) - 1.0).clamp(-0.015, 0.05);
    let growth = (growth * 1e5).round() / 1e5;
    let limits = rings.iter().map(|r| { let mut r = simple(r, (wide / 800.0).min(0.05 * area(r).abs().sqrt())); if area(&r) > 0.0 { r.reverse() } r }).collect();
    Ok(Sheet {
        name: t.full(),
        code: format!("geonames {}", t.id),
        currency: country.money.clone(),
        land: country.land,
        drive_left: country.left,
        credit: "WorldPop, Overture Maps Foundation, OpenStreetMap contributors, World Bank, GeoNames".into(),
        middle,
        jobs_growth: growth,
        homes_growth: growth,
        limits,
        zones,
    })
}

/// Figures no finer than they are known.
fn tidy(z: &mut Zone, k: usize) {
    z.id = format!("{}", k + 1);
    z.at = z.at.map(|v| (v * 1000.0).round() / 1000.0);
    z.km2 = (z.km2 * 1000.0).round() / 1000.0;
    let digits = |v: &mut f64| *v = (*v * 10.0).round() / 10.0;
    [&mut z.people, &mut z.homes, &mut z.lived_in, &mut z.workers, &mut z.all_jobs, &mut z.services].into_iter().chain(&mut z.jobs).for_each(digits);
    let scale = 10f64.powf(z.income.max(1.0).log10().floor() - 2.0);
    z.income = (z.income / scale).round() * scale;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::CityData;

    fn town(people: u32) -> Town {
        Town { id: 7, name: "Testville".into(), plain: "Testville".into(), country: ["NZ".into(), "New Zealand".into()], at: [-40.0, 175.0], people, ..Default::default() }
    }

    /// So many people on every square for 40 kilometres around.
    fn crowd(each: impl Fn(f64) -> f64) -> People {
        let mut p = People { west: 174.0, north: -39.0, step: 1.0 / 120.0, all: HashMap::new() };
        let flat = Flat { middle: town(0).at };
        for s in (0..240).flat_map(|x| (0..240).map(move |y| [x, y])) {
            let km = far(flat.local(p.middle(s)), [0.0; 2]);
            if km < 40.0 && each(km) > 0.0 {
                p.all.insert(s, each(km));
            }
        }
        p
    }

    fn ring(half: f64) -> Vec<[f64; 2]> {
        let flat = Flat { middle: town(0).at };
        [[-half, -half], [half, -half], [half, half], [-half, half], [-half, -half]].map(|p| flat.back(p)).to_vec()
    }

    #[test]
    fn a_town_is_made_from_maps_alone() {
        let raw = Raw {
            border: vec![ring(4.0)],
            now: crowd(|km| 2400.0 * (-km / 3.0).exp()),
            then: crowd(|km| 2000.0 * (-km / 3.0).exp()),
            years: 10.0,
            built: vec![Built { at: [175.0, -40.0], floor: 90.0 }],
            work: vec![([175.001, -40.0], 0, 8.0); 200],
            roads: vec![([175.0, -40.001], [21_000.0, 4.0])],
        };
        let country = Country::named("NZ").unwrap();
        let sheet = make(&raw, &town(60_000), &country).unwrap();
        // It can be read like any other city.
        let city = CityData::read(&serde_json::to_string(&sheet).unwrap()).unwrap();
        assert!(city.southern() && city.drive_left && city.name == "Testville, New Zealand");
        let sum = |inside: bool, of: fn(&Zone) -> f64| city.zones.iter().filter(|z| z.inside == inside).map(of).sum::<f64>();
        let rings = [Flat { middle: town(0).at }.ring(&ring(4.0))];
        let live = raw.now.within(&rings, Flat { middle: town(0).at });
        assert!((sum(true, |z| z.people) / live - 1.0).abs() < 0.05, "{} of {live}", sum(true, |z| z.people));
        assert!(sum(false, |z| z.people) > 1000.0, "neighbors come to shop");
        assert!((sum(true, |z| z.km2) / 64.0 - 1.0).abs() < 0.03 && city.zones.iter().all(|z| z.inside == (z.outline.len() > 3)));
        // Everybody who works has a job somewhere, more of them where the businesses are.
        let work = (sum(true, |z| z.all_jobs) + sum(false, |z| z.all_jobs)) / (sum(true, |z| z.workers) + sum(false, |z| z.workers));
        assert!((work - 1.0).abs() < 0.01, "{work}");
        let busiest = city.zones.iter().max_by(|a, b| a.jobs[0].total_cmp(&b.jobs[0])).unwrap();
        assert!(far(busiest.at, [0.0; 2]) < 1.5 && busiest.cars > 15_000.0);
        // 1.2 times as many people after ten years.
        assert!((city.homes_growth - 0.0184).abs() < 0.001, "{}", city.homes_growth);

        let nobody = Raw { now: crowd(|km| if km > 30.0 { 5.0 } else { 0.0 }), ..raw };
        assert!(make(&nobody, &town(0), &country).is_err());
    }

    #[test]
    fn a_town_ends_where_the_map_says_or_else_where_its_people_do() {
        let people = crowd(|_| 1000.0);
        let area = |name: &str, group: &str, half: f64| Feature { shape: Shape::Area(vec![ring(half)]), group: group.into(), class: "land".into(), name: Some(name.into()), height: None, floors: None, sure: None };
        let inside = |r: &[Vec<[f64; 2]>]| { let flat = Flat { middle: town(0).at }; people.within(&r.iter().map(|r| flat.ring(r)).collect::<Vec<_>>(), flat) };
        let all = [area("New Zealand", "region", 300.0), area("Testville", "county", 38.0), area("testville", "locality", 6.0), area("Old Town", "borough", 5.0)];
        let found = border(&all, &town(200_000), &people).unwrap();
        assert!((inside(&found) / 200_000.0 - 1.0).abs() < 0.2, "{}", inside(&found));
        // One of another name will do if as many people live there, and none if not.
        assert!(border(&all[3..], &town(150_000), &people).is_some());
        assert!(border(&all[3..], &town(2_000_000), &people).is_none());
        assert!(border(&all[..1], &town(200_000), &people).is_none());

        assert!((inside(&circle(&town(200_000), &people)) / 200_000.0 - 1.0).abs() < 0.1);
        // Some towns are said to have more people than there are for miles around.
        assert!(inside(&circle(&town(50_000_000), &people)) > 2_500_000.0);
    }

    #[test]
    fn kinds_of_businesses_are_known_by_patterns() {
        assert!(fits("*_store", "shoe_store") && fits("bank", "bank") && fits("a*b*c", "a--b--c"));
        assert!(!fits("bank", "banks") && !fits("*_store", "store_front") && !fits("a*b*c", "a--c"));
        let g = Guesses::usual();
        assert!(g.places.iter().all(|p| KINDS.contains(&p.trade.as_str()) && p.jobs > 0.0));
        assert!(KINDS.iter().all(|k| g.usual.of_100.contains_key(*k)));
    }

    #[test]
    fn the_list_of_countries_is_sound() {
        let all: Vec<&str> = include_str!("../../data/countries.csv").lines().skip(1).collect();
        assert!(all.len() > 180);
        for line in all {
            let c = Country::named(&line[..2]).unwrap_or_else(|| panic!("{line}"));
            assert!((0.1..1.5).contains(&c.level) && (300.0..400_000.0).contains(&c.income) && (1.5..10.0).contains(&c.household) && (0.1..0.8).contains(&c.working) && c.rate > 0.0 && (0.0..0.6).contains(&c.tax), "{line}");
        }
    }
}
