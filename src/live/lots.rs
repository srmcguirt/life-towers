//! Empty lots in a town anywhere. Many counties, states and countries show their land records on the web.
//! The game looks for such a map, takes the outlines of the lots without a building, and asks for nothing
//! about who owns them. Where it finds none, open ground beside the streets stands in for lots, which is
//! only a guess.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use serde::Deserialize;
use serde_json::Value;

use super::names::Town;
use super::shape::{Flat, Near, far, simple};
use super::{EMPTY, Say, Source, Sure, web};
use crate::city::CityData;
use crate::site::layout::along;
use crate::site::map::{Cover, Point, area, inside};
use crate::site::overture::{Atlas, Bounds, Feature, Layer, Shape};

/// The town is looked through in squares this many kilometres wide, the busiest first, and at most so many.
const SQUARE: f64 = 4.0;
const SQUARES: usize = 24;
/// Square metres of the lots that are kept.
const SIZES: [f64; 2] = [900.0, 80_000.0];
/// The longest list, so that the map stays quick.
const MOST: usize = 3000;
/// How far from a lot its streets are listed, in kilometres.
const CLOSE: f64 = 0.06;
/// Width of the spot on which a map of lots is tried out, in kilometres.
const TRIAL: f64 = 0.6;
/// Where people list the maps they show.
const FINDER: &str = "https://www.arcgis.com/sharing/rest/search";
/// Fineness of the picture of the ground, in metres.
const CELL: f32 = 2.5;
/// Questions to a map service at the same time, so as not to be a burden.
const AT_ONCE: usize = 6;
/// Empty lots that make a large town worth playing.
const ENOUGH: f64 = 10.0;
/// Records with fewer lots of a useful size than this in a square do not know it.
const FEW: usize = 10;
/// How long to go on reading the lots of one service.
const PATIENCE: Duration = Duration::from_secs(75);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Known {
    /// Countries, or parts of one, as GeoNames writes them: "NL" or "AU.02".
    at: Vec<String>,
    url: String,
    credit: String,
    /// Not one of the usual map services, but one that answers a web address with shapes. This many at once.
    shapes: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Rules {
    parcels: Vec<Known>,
    search: Search,
    open: Open,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    titles: Vec<String>,
    /// Parts of the names of fields that could tell what stands on a lot, and of those that are never asked for.
    tell: Vec<String>,
    never: Vec<String>,
    /// Names of the field with the value of the land, without its building.
    worth: Vec<String>,
    /// Parts of the names of fields that could hold the size of a lot.
    size: Vec<String>,
    /// Words in those fields that tell that a lot is not for sale.
    stays: Vec<String>,
    /// Parts of the names of fields that hold the owner, and of those that only look like it.
    owner: Vec<String>,
    not_owner: Vec<String>,
    /// Owners that do not sell, as patterns.
    keep: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    /// Metres from the middle of a street, by its class, that belong to it.
    streets: HashMap<String, f32>,
    /// Land that could be sold, by the map's classes. Everything else, such as parks, stays as it is.
    free: Vec<String>,
    yard: f32,
    narrow: f32,
    block: f32,
}

impl Rules {
    fn usual() -> &'static Rules {
        static ALL: OnceLock<Rules> = OnceLock::new();
        ALL.get_or_init(|| toml::from_str(super::CONFIG).expect("config/live.toml is valid"))
    }
}

/// A map of land records on the web.
#[derive(Clone, Debug)]
struct Records {
    url: String,
    credit: String,
    id: String,
    tell: Vec<String>,
    /// The last of these is what the land is worth.
    worth: bool,
    /// Which lots to send, in the service's own language.
    only: String,
    shapes: Option<usize>,
}

/// One lot of the records, in kilometres from the middle of the city.
#[derive(Clone, Debug)]
struct Parcel {
    id: String,
    ring: Vec<[f64; 2]>,
    about: Vec<String>,
}

struct Street {
    name: String,
    class: String,
    line: Vec<[f64; 2]>,
}

/// What is on the ground in the squares that are looked through.
struct Ground {
    streets: Vec<Street>,
    /// Buildings: the middle of each, and the square metres of the rectangle around it.
    buildings: Vec<([f64; 2], [f64; 2])>,
    shops: Vec<[f64; 2]>,
    uses: Vec<(String, Vec<Vec<[f64; 2]>>)>,
}

fn middle(ring: &[[f64; 2]]) -> [f64; 2] {
    let n = ring.len().max(1) as f64;
    [0, 1].map(|k| ring.iter().map(|p| p[k]).sum::<f64>() / n)
}

/// Square metres.
fn size(ring: &[[f64; 2]]) -> f64 {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs() * 5e5
}

fn within(p: [f64; 2], ring: &[[f64; 2]]) -> bool {
    let mut odd = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

/// The low and the high corner of the rectangle around some points, and a margin.
fn frame(all: &[[f64; 2]], more: f64) -> [[f64; 2]; 2] {
    all.iter().fold([[f64::MAX; 2], [f64::MIN; 2]], |[lo, hi], p| [[lo[0].min(p[0] - more), lo[1].min(p[1] - more)], [hi[0].max(p[0] + more), hi[1].max(p[1] + more)]])
}

/// The squares to look through, by their middles: the busiest one and then some of every kind down to the quiet edge
/// of the town, where most of the empty land is.
fn squares(city: &CityData, most: usize) -> Vec<[f64; 2]> {
    let mut all: BTreeMap<[i64; 2], f64> = BTreeMap::new();
    for z in city.zones.iter().filter(|z| z.inside) {
        // A large neighborhood reaches over several squares.
        let spots: Vec<[f64; 2]> = z.outline.iter().map(|p| [(p[0] as f64 + z.at[0]) / 2.0, (p[1] as f64 + z.at[1]) / 2.0]).chain([z.at]).collect();
        let each = (z.people + z.all_jobs + 1.0) / spots.len() as f64;
        for s in spots {
            *all.entry(s.map(|v| (v / SQUARE).floor() as i64)).or_default() += each;
        }
    }
    let mut all: Vec<_> = all.into_iter().collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    let some = all.iter().filter(|s| s.1 > 0.05 * all[0].1).count();
    let n = most.min(some);
    (0..n).map(|k| all[k * some / n].0.map(|v| (v as f64 + 0.5) * SQUARE)).collect()
}

fn ground(atlas: &Atlas, flat: Flat, areas: &[Bounds]) -> Result<Ground, String> {
    let layer = |kind, names, shapes| Layer { kind, class: "basic_category", names, shapes };
    let line = |l: &[[f64; 2]]| l.iter().map(|&p| flat.local(p)).collect::<Vec<_>>();
    let rings = |f: Feature| if let Shape::Area(r) = &f.shape { Some((f.class.clone(), r.iter().map(|r| line(r)).collect::<Vec<_>>())) } else { None };
    let kinds = ["base/land_use", "base/water", "base/infrastructure"];
    std::thread::scope(|s| {
        let streets = s.spawn(|| atlas.read_as(layer("transportation/segment", true, true), areas, |f| {
            let Shape::Line(l) = &f.shape else { return None };
            let class = if f.group == "road" { f.class.clone() } else { "rail".into() };
            Some(Street { name: f.name.unwrap_or_default().replace([',', ':', '|', '\n', '"'], " "), class, line: line(l) })
        }));
        let buildings = s.spawn(|| atlas.read_as(layer("buildings/building", false, false), areas, |f| {
            let Shape::Area(r) = &f.shape else { return None };
            let [low, high] = frame(&line(&r[0]), 0.0);
            Some(([(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0], [high[0] - low[0], high[1] - low[1]]))
        }));
        let shops = s.spawn(|| atlas.read_as(layer("places/place", false, false), areas, |f| {
            let Shape::Area(r) = &f.shape else { return None };
            f.sure.is_none_or(|s| s > 0.4).then(|| flat.local(r[0][0]))
        }));
        let uses = web::several(&kinds, 3, |k| atlas.read_as(layer(k, false, true), areas, |f| {
            // Everything wet is the same here.
            let f = if *k == "base/water" { Feature { class: "water".into(), ..f } } else { f };
            rings(f)
        }));
        let gone = |_| Err("the download broke off".to_owned());
        Ok(Ground {
            streets: streets.join().unwrap_or_else(|_| Err("the download broke off".into()))?,
            buildings: buildings.join().unwrap_or_else(gone)?,
            shops: shops.join().unwrap_or_else(|_| Err("the download broke off".into()))?,
            uses: uses.into_iter().collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect(),
        })
    })
}

/// Does a word contain one of these, in large or small letters?
fn has(name: &str, any: &[String]) -> bool {
    let name = name.to_lowercase();
    any.iter().any(|a| name.contains(a.as_str()))
}

/// The lots in a box, in kilometres, and whether there are more than the service sends at once.
fn parcels(web: &ureq::Agent, r: &Records, flat: Flat, low: [f64; 2], high: [f64; 2]) -> Result<(Vec<Parcel>, bool), String> {
    let [w, s, e, n] = flat.bounds(low, high).map(|v| format!("{v:.6}"));
    let ring = |line: &Value| line.as_array().map(|l| l.iter().filter_map(|p| Some(flat.local([p[0].as_f64()?, p[1].as_f64()?]))).collect::<Vec<_>>());
    // Of a lot in several parts, the largest.
    let largest = |rings: Vec<Vec<[f64; 2]>>| rings.into_iter().filter(|r| r.len() > 3).max_by(|a, b| size(a).total_cmp(&size(b))).map(|mut r| { r.pop(); r });
    let text = |v: &Value| match v { Value::String(s) => s.trim().to_owned(), Value::Null => String::new(), v => v.to_string() };
    if let Some(most) = r.shapes {
        let url = ["{w}", "{s}", "{e}", "{n}"].iter().zip([&w, &s, &e, &n]).fold(r.url.clone(), |u, (k, v)| u.replace(k, v));
        let got = web::json(web, &url)?;
        let all = got["features"].as_array().ok_or("the land records have changed")?;
        let out = all.iter().filter_map(|f| {
            let g = &f["geometry"];
            let parts = match g["type"].as_str()? { "Polygon" => vec![&g["coordinates"][0]], "MultiPolygon" => g["coordinates"].as_array()?.iter().map(|p| &p[0]).collect(), _ => return None };
            Some(Parcel { id: text(&f["id"]), ring: largest(parts.into_iter().filter_map(ring).collect())?, about: Vec::new() })
        });
        return Ok((out.collect(), all.len() >= most));
    }
    let around = [w, s, e, n].join(",");
    let fields = [std::slice::from_ref(&r.id), &r.tell[..]].concat().join(",");
    let form = [("where", r.only.as_str()), ("geometry", &around), ("geometryType", "esriGeometryEnvelope"), ("inSR", "4326"), ("outSR", "4326"), ("spatialRel", "esriSpatialRelIntersects"), ("outFields", &fields), ("returnGeometry", "true"), ("geometryPrecision", "7"), ("maxAllowableOffset", "0.000005"), ("f", "json")];
    let got = web::ask(web, &format!("{}/query", r.url), &form)?;
    let all = got["features"].as_array().ok_or("the land records have changed")?;
    let out = all.iter().filter_map(|f| {
        let rings = f["geometry"]["rings"].as_array()?.iter().filter_map(ring).collect();
        Some(Parcel { id: text(&f["attributes"][&r.id]), ring: largest(rings)?, about: r.tell.iter().map(|t| text(&f["attributes"][t])).collect() })
    });
    Ok((out.collect(), got["exceededTransferLimit"].as_bool().unwrap_or(false)))
}

/// All lots in a box, asked for in smaller ones where there are too many.
fn all_in(web: &ureq::Agent, r: &Records, flat: Flat, low: [f64; 2], high: [f64; 2]) -> Result<Vec<Parcel>, String> {
    let (all, more) = parcels(web, r, flat, low, high)?;
    if !more || high[0] - low[0] < 0.1 {
        return Ok(all);
    }
    let [x, y] = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    let parts = [(low, [x, y]), ([x, low[1]], [high[0], y]), ([low[0], y], [x, high[1]]), ([x, y], high)];
    Ok(parts.into_iter().map(|(low, high)| all_in(web, r, flat, low, high)).collect::<Result<Vec<_>, _>>()?.concat())
}

/// A busy spot in a square, to try out maps of lots on: the middle of the 600 metres with the most buildings.
fn busy(g: &Ground, square: [f64; 2]) -> Option<[f64; 2]> {
    let mut all: BTreeMap<[i64; 2], usize> = BTreeMap::new();
    for (at, _) in g.buildings.iter().filter(|b| (0..2).all(|k| (b.0[k] - square[k]).abs() < SQUARE / 2.0)) {
        *all.entry(at.map(|v| (v / TRIAL).floor() as i64)).or_default() += 1;
    }
    all.into_iter().filter(|a| a.1 >= 20).max_by_key(|a| a.1).map(|(c, _)| c.map(|v| (v as f64 + 0.5) * TRIAL))
}

/// Open a layer of a map service and try it out: how much of what is built around a spot stands on one of its lots?
fn try_out(web: &ureq::Agent, url: &str, credit: &str, flat: Flat, spot: [f64; 2], g: &Ground) -> Option<(f64, Records)> {
    let rules = &Rules::usual().search;
    let about = web::ask_once(web, url, &[("f", "json")]).ok()?;
    if about["geometryType"] != "esriGeometryPolygon" {
        return None;
    }
    let fields: Vec<(&str, &str)> = about["fields"].as_array()?.iter().filter_map(|f| Some((f["name"].as_str()?, f["type"].as_str()?))).collect();
    let id = about["objectIdField"].as_str().or_else(|| fields.iter().find(|f| f.1 == "esriFieldTypeOID").map(|f| f.0))?.to_owned();
    // It becomes part of a question to the service, so it had better be a plain name.
    let plain = |f: &str| f.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '(' | ')'));
    let number = |f: &(&str, &str)| matches!(f.1, "esriFieldTypeDouble" | "esriFieldTypeSingle" | "esriFieldTypeInteger");
    let sizes: Vec<&str> = about["geometryProperties"]["shapeAreaFieldName"].as_str().into_iter().filter(|a| fields.iter().any(|f| f.0 == *a)).chain(fields.iter().filter(|f| number(f) && has(f.0, &rules.size)).map(|f| f.0)).filter(|f| plain(f)).take(4).collect();
    let mut r = Records { url: url.to_owned(), credit: credit.to_owned(), id, tell: sizes.iter().map(|f| f.to_string()).collect(), worth: false, only: "1=1".into(), shapes: None };
    let [low, high] = [-0.5, 0.5].map(|k| spot.map(|v| v + k * TRIAL));
    let here = parcels(web, &r, flat, low, high).ok()?.0;
    let built: Vec<[f64; 2]> = g.buildings.iter().map(|b| b.0).filter(|b| (0..2).all(|k| b[k] > low[k] && b[k] < high[k])).collect();
    let lots: Vec<(&Parcel, f64)> = here.iter().map(|p| (p, size(&p.ring))).filter(|p| p.1 < 1.5 * SIZES[1]).collect();
    let on = |b: &[f64; 2]| lots.iter().any(|p| within(*b, &p.0.ring));
    let knows = built.iter().filter(|b| on(b)).count() as f64 / built.len().max(1) as f64;
    // A map of zones or of streets has buildings on its areas too, but many on each.
    let used = lots.iter().filter(|p| built.iter().any(|b| within(*b, &p.0.ring))).count();
    if lots.len() < 15 || used * 8 < built.len() || knows < 0.6 {
        return None;
    }
    // The size of a lot can be in any unit, so it is learned from these.
    for (k, field) in sizes.iter().enumerate() {
        let mut unit: Vec<f64> = lots.iter().filter_map(|p| Some(p.0.about[k].parse::<f64>().ok()? / p.1)).filter(|u| *u > 0.0).collect();
        unit.sort_by(f64::total_cmp);
        if unit.len() * 10 > lots.len() * 9 && unit[unit.len() * 9 / 10] < 1.15 * unit[unit.len() / 10] {
            let [least, most] = SIZES.map(|m2| m2 * unit[unit.len() / 2]);
            r.only = format!("{field} > {least:.12} AND {field} < {most:.12}");
            break;
        }
    }
    // Cities, churches and schools do not sell. The service leaves them out, and never sends a name.
    let owner = fields.iter().find(|f| f.1 == "esriFieldTypeString" && plain(f.0) && has(f.0, &rules.owner) && !has(f.0, &rules.not_owner)).map(|f| f.0);
    if let Some(o) = owner {
        let any: Vec<String> = rules.keep.iter().map(|k| format!("UPPER({o}) LIKE '{k}'")).collect();
        let only = format!("({}) AND ({o} IS NULL OR NOT ({}))", r.only, any.join(" OR "));
        let around = flat.bounds(low, high).map(|v| format!("{v:.6}")).join(",");
        let count = |only: &str| web::ask_once(web, &format!("{url}/query"), &[("where", only), ("geometry", &around), ("geometryType", "esriGeometryEnvelope"), ("inSR", "4326"), ("spatialRel", "esriSpatialRelIntersects"), ("returnCountOnly", "true"), ("f", "json")]).ok()?["count"].as_u64();
        if let (Some(some), Some(all)) = (count(&only), count(&r.only))
            && some > 0
            && some * 3 > all
        {
            r.only = only;
        }
    }
    r.tell = fields.iter().map(|f| f.0).filter(|f| plain(f) && has(f, &rules.tell) && !has(f, &rules.never)).take(16).map(str::to_owned).collect();
    if let Some(worth) = rules.worth.iter().find_map(|w| fields.iter().find(|f| plain(f.0) && f.0.to_lowercase().replace('_', "").ends_with(w.as_str()))) {
        r.tell.retain(|t| t != worth.0);
        r.tell.push(worth.0.to_owned());
        r.worth = true;
    }
    Some((knows, r))
}

/// The address of a service on the web, for a safe connection. Anybody can list an address, so one that leads into the
/// player's own network is left alone.
fn public(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', ':', '?', '#']).next()?.to_lowercase();
    let (_, last) = host.rsplit_once('.')?;
    let named = last.chars().all(|c| c.is_ascii_alphabetic()) && !matches!(last, "" | "local" | "localhost" | "internal" | "lan" | "home" | "intranet");
    named.then(|| format!("https://{rest}"))
}

/// Maps of lots that somebody shows on the web and that reach over the town, the most used first.
fn search(web: &ureq::Agent, town: &Town) -> Vec<(String, String)> {
    let rules = &Rules::usual().search;
    let what = format!("title:({}) (type:\"Feature Service\" OR type:\"Map Service\") access:public", rules.titles.join(" OR "));
    let [lat, lon] = town.at;
    let around = [lon - 0.05, lat - 0.05, lon + 0.05, lat + 0.05].map(|v| format!("{v:.4}")).join(",");
    let pages = web::several(&["1", "101"], 2, |start| web::ask(web, FINDER, &[("q", &what), ("bbox", &around), ("num", "100"), ("start", start), ("f", "json")]));
    let mut all: Vec<(u64, String, String)> = Vec::new();
    for i in pages.iter().flatten().filter_map(|p| p["results"].as_array()).flatten() {
        let (Some(url), Some([low, high])) = (i["url"].as_str().and_then(public), i["extent"].as_array().and_then(|e| e.first_chunk())) else { continue };
        let [Some(w), Some(s), Some(e), Some(n)] = [&low[0], &low[1], &high[0], &high[1]].map(Value::as_f64) else { continue };
        // One that shows half of the world shows no lots.
        if e - w < 14.0 && w <= lon && lon <= e && s <= lat && lat <= n && all.iter().all(|a| a.1 != url) {
            let words = |of: &str| i[of].as_str().map(|c| c.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|c| !c.is_empty() && !c.contains('<') && c.chars().count() < 80);
            let credit = words("accessInformation").or_else(|| Some(format!("{} on ArcGIS", words("title")?)));
            all.push((i["numViews"].as_u64().unwrap_or(0), url, credit.unwrap_or_else(|| "ArcGIS".to_owned())));
        }
    }
    all.sort_by_key(|a| std::cmp::Reverse(a.0));
    all.into_iter().take(20).map(|a| (a.1, a.2)).collect()
}

/// The map that knows a spot best. Among equals it is the one that most people use.
fn best(web: &ureq::Agent, found: &[(String, String)], flat: Flat, spot: [f64; 2], g: &Ground) -> Option<Records> {
    let tried = web::several(found, 10, |(url, credit)| {
        let layers = if url.rsplit('/').next().is_some_and(|l| l.parse::<u32>().is_ok()) {
            vec![url.clone()]
        } else {
            let about = web::ask_once(web, url, &[("f", "json")]).ok()?;
            let all: Vec<(u64, String)> = about["layers"].as_array()?.iter().filter(|l| l["geometryType"].is_null() || l["geometryType"] == "esriGeometryPolygon").filter_map(|l| Some((l["id"].as_u64()?, l["name"].as_str()?.to_lowercase()))).collect();
            let named: Vec<_> = all.iter().filter(|l| ["parcel", "cadast", "lot", "propert"].iter().any(|n| l.1.contains(n))).collect();
            let some = if named.is_empty() { all.iter().take(2).collect() } else { named };
            some.iter().take(2).map(|l| format!("{url}/{}", l.0)).collect()
        };
        layers.iter().filter_map(|l| try_out(web, l, credit, flat, spot, g)).max_by(|a, b| a.0.total_cmp(&b.0))
    });
    // Twentieths, so that a building or two do not decide. One that also says what stands on a lot is worth another.
    let mut all: Vec<(i64, Records)> = tried.into_iter().flatten().map(|(knows, r)| ((knows * 20.0) as i64 + !r.tell.is_empty() as i64, r)).collect();
    all.sort_by_key(|a| std::cmp::Reverse(a.0));
    all.into_iter().next().map(|a| a.1)
}

/// Which of the lots without a building on the map are built on, by their records? Every service has its own words
/// and codes for that, so the game learns them: a word found mostly on lots with a building means built, and one
/// found mostly on lots without means empty.
fn learn(free: &[&Parcel], built: &[Parcel]) -> Vec<bool> {
    let mut best: (f64, Vec<bool>) = (0.72, vec![false; free.len()]);
    for f in 0..free.first().map_or(0, |p| p.about.len()) {
        let all = || free.iter().copied().chain(built).map(|p| p.about[f].as_str());
        let number = |v: &str| v.replace([',', '$'], "").parse::<f64>().ok();
        let numbers = all().filter(|v| v.is_empty() || number(v).is_some()).count() * 10 > all().count() * 9;
        let different = all().collect::<HashSet<_>>().len();
        // An amount is only told apart from nothing at all.
        let amount = numbers && different > 40;
        if different < 2 || (!numbers && different > 400) {
            continue;
        }
        let word = |v: &str| if amount { if number(v).is_some_and(|v| v > 0.0) { "+" } else { "0" }.to_owned() } else { v.to_uppercase() };
        let mut seen: HashMap<String, [f64; 2]> = HashMap::new();
        for (k, v) in all().enumerate() {
            seen.entry(word(v)).or_default()[(k >= free.len()) as usize] += 1.0;
        }
        // One that is rare tells nothing.
        let says = |p: &Parcel| seen.get(&word(&p.about[f])).filter(|s| s[0] + s[1] >= 5.0).map(|s| s[1] > 0.4 * (s[0] + s[1]));
        let right = |lots: &mut dyn Iterator<Item = &Parcel>, b: bool| { let all: Vec<bool> = lots.map(|p| says(p) == Some(b)).collect(); all.iter().filter(|r| **r).count() as f64 / all.len().max(1) as f64 };
        let good = (right(&mut free.iter().copied(), false) + right(&mut built.iter(), true)) / 2.0;
        if good > best.0 {
            best = (good, free.iter().map(|p| says(p) == Some(true)).collect());
        }
    }
    best.1
}

/// The ground in one square, painted in letters: `x` for what stays as it is, `r` for streets, `h` for homes, `b` for
/// business, and a dot for the rest. With buildings and their yards, if wanted.
fn picture(g: &Ground, square: [f64; 2], buildings: bool) -> Cover {
    let open = &Rules::usual().open;
    let cells = (SQUARE * 1000.0 / CELL as f64) as usize;
    let mut c = Cover { step: CELL, cells, kinds: vec![b'.'; cells * cells] };
    let here = |p: [f64; 2]| [0, 1].map(|k| ((p[k] - square[k]) * 1000.0) as f32);
    let near = |line: &[[f64; 2]]| { let [low, high] = frame(line, 0.03); (0..2).all(|k| low[k] < square[k] + SQUARE / 2.0 && high[k] > square[k] - SQUARE / 2.0) };
    for free in [true, false] {
        for (class, rings) in g.uses.iter().filter(|u| open.free.contains(&u.0) == free && near(&u.1[0])) {
            let kind = match class.as_str() { "residential" => b'h', "commercial" | "retail" | "industrial" => b'b', _ if free => b'.', _ => b'x' };
            if kind != b'.' {
                c.paint(kind, &rings.iter().map(|r| r.iter().map(|&p| here(p)).collect()).collect::<Vec<_>>());
            }
        }
    }
    for s in g.streets.iter().filter(|s| near(&s.line)) {
        let wide = open.streets.get(&s.class).or(open.streets.get("other")).copied().unwrap_or(2.0);
        for w in s.line.windows(2) {
            let (a, b) = (here(w[0]), here(w[1]));
            let long = (b[0] - a[0]).hypot(b[1] - a[1]);
            if long > 0.0 {
                let off = [-(b[1] - a[1]) / long * wide, (b[0] - a[0]) / long * wide];
                c.paint(b'r', &[vec![[a[0] + off[0], a[1] + off[1]], [b[0] + off[0], b[1] + off[1]], [b[0] - off[0], b[1] - off[1]], [a[0] - off[0], a[1] - off[1]]]]);
            }
        }
    }
    if buildings {
        for (at, wide) in g.buildings.iter().filter(|b| near(&[b.0])) {
            let ([x, y], [w, h]) = (here(*at), wide.map(|v| v as f32 * 500.0 + open.yard));
            c.paint(b'x', &[vec![[x - w, y - h], [x + w, y - h], [x + w, y + h], [x - w, y + h]]]);
        }
    }
    c
}

/// A lot for the list: its number, whether it is for shops, and its outline in kilometres.
struct Empty {
    id: String,
    shops: bool,
    ring: Vec<[f64; 2]>,
}

/// Shops or homes? What the map calls the land comes first, and then what is around it. This was right for about
/// four of five lots in the six cities whose tax offices say it.
fn for_shops(ring: &[[f64; 2]], home: f64, trade: f64, streets: &[&Street], shops: &Near) -> bool {
    let at = middle(ring);
    let half = size(ring).sqrt() / 2000.0;
    let around = |m: f64| shops.within(at, half + m / 1000.0).count();
    let main = streets.iter().filter(|s| matches!(s.class.as_str(), "trunk" | "primary" | "secondary" | "tertiary")).any(|s| {
        let line: Vec<Point> = s.line.iter().map(|p| [0, 1].map(|k| ((p[k] - at[k]) * 1000.0) as f32)).collect();
        (along([0.0; 2], &line) as f64) < half * 1000.0 + 50.0
    });
    trade > 0.4 || if home > 0.4 { main && around(120.0) >= 4 } else { around(120.0) >= 2 || main && around(200.0) >= 1 }
}

fn in_square(p: [f64; 2], square: [f64; 2]) -> bool {
    (0..2).all(|k| (p[k] - square[k]).abs() <= SQUARE / 2.0)
}

/// The lots without a building in the records of a county or a country, and the squares that these records know.
fn real(web: &ureq::Agent, r: &Records, flat: Flat, city: &CityData, squares: &[[f64; 2]], g: &Ground, streets: &Streets, shops: &Near, say: Say) -> Result<(Vec<Empty>, Vec<[f64; 2]>), String> {
    let n = if r.shapes.is_some() { 12 } else { 2 };
    let step = SQUARE / n as f64;
    let boxes: Vec<[f64; 2]> = squares.iter().flat_map(|s| (0..n * n).map(move |k| [s[0] - SQUARE / 2.0 + (k % n) as f64 * step, s[1] - SQUARE / 2.0 + (k / n) as f64 * step])).collect();
    let (start, done) = (Instant::now(), AtomicUsize::new(0));
    let got = web::several(&boxes, AT_ONCE, |low| {
        // Better a few lots less than to wait for a service that is busy with others. One that has hardly begun when a
        // quarter of the time is over will not make it.
        let gone = start.elapsed();
        if gone > PATIENCE || gone > PATIENCE / 4 && done.load(Relaxed) * 5 < boxes.len() {
            return Err("it takes too long".to_owned());
        }
        let got = all_in(web, r, flat, *low, low.map(|v| v + step));
        let n = done.fetch_add(1, Relaxed) + 1;
        if n * 4 % boxes.len() < 4 && n < boxes.len() {
            say(&format!("Reading the lots: {}, {}% done", r.credit, 100 * n / boxes.len()));
        }
        got
    });
    let failed = got.iter().filter(|g| g.is_err()).count();
    if failed * 4 > boxes.len() {
        return Err(got.into_iter().find_map(Result::err).unwrap_or_default());
    }
    let mut seen = HashSet::new();
    let all: Vec<Parcel> = got.into_iter().flatten().flatten().filter(|p| (SIZES[0]..SIZES[1]).contains(&size(&p.ring)) && seen.insert(middle(&p.ring).map(|v| (v * 1000.0) as i64))).collect();
    // A map of a few streets that somebody drew is no record of a town.
    let known = squares.iter().copied().filter(|&s| all.iter().filter(|p| in_square(middle(&p.ring), s)).count() >= FEW).collect();
    let near = Near::new(&g.buildings.iter().map(|b| b.0).collect::<Vec<_>>());
    // Not a shed.
    let real = |k: usize| g.buildings[k].1.iter().product::<f64>() * 1e6 > 25.0;
    let (built, free): (Vec<Parcel>, Vec<Parcel>) = all.into_iter().partition(|p| {
        let [low, high] = frame(&p.ring, 0.0);
        near.within([(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0], far(low, high) / 2.0).any(|k| real(k) && within(g.buildings[k].0, &p.ring))
    });
    // Streets have lots of their own too, and so have parks.
    let stays = &Rules::usual().search.stays;
    let free: Vec<(Parcel, f64, f64)> = web::several(squares, 4, |&s| {
        let c = picture(g, s, false);
        let here = |m: [f64; 2]| (0..2).all(|k| m[k] >= s[k] - SQUARE / 2.0 && m[k] < s[k] + SQUARE / 2.0) && inside_town(m, city);
        free.iter().filter(|p| here(middle(&p.ring)) && !p.about.iter().any(|a| has(a, stays))).filter_map(|p| {
            let [all, no, home, trade] = on(&c, s, &p.ring);
            (all > 0.0 && no / all < 0.35).then(|| (p.clone(), home / all, trade / all))
        }).collect::<Vec<_>>()
    }).into_iter().flatten().collect();
    let says = learn(&free.iter().map(|f| &f.0).collect::<Vec<_>>(), &built);
    // Land that is worth next to nothing is a swamp, or belongs to all the neighbors together.
    let worth = |p: &Parcel| p.about.last().filter(|_| r.worth).and_then(|w| w.replace([',', '$'], "").parse::<f64>().ok()).unwrap_or(0.0) / size(&p.ring);
    let mut usual: Vec<f64> = built.iter().map(worth).collect();
    usual.sort_by(f64::total_cmp);
    let least = usual.get(usual.len() / 2).map_or(0.0, |w| w / 20.0);
    let empty = free.into_iter().zip(says).filter(|((p, ..), built)| !built && worth(p) >= least).map(|((p, home, trade), _)| Empty { id: p.id, shops: for_shops(&p.ring, home, trade, &streets.near(&p.ring), shops), ring: p.ring });
    Ok((empty.collect(), known))
}

fn inside_town(p: [f64; 2], city: &CityData) -> bool {
    city.limits.is_empty() || city.limits.iter().filter(|r| inside(p.map(|v| v as f32), r)).count() % 2 == 1
}

/// How much of a lot is in the picture, and how much of that stays as it is, is among homes, and among business.
fn on(c: &Cover, square: [f64; 2], ring: &[[f64; 2]]) -> [f64; 4] {
    let ring: Vec<Point> = ring.iter().map(|p| [0, 1].map(|k| ((p[k] - square[k]) * 1000.0) as f32)).collect();
    let low = ring.iter().fold([f32::MAX; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
    let high = ring.iter().fold([f32::MIN; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
    let mut out = [0.0; 4];
    let step = 2.0 * CELL;
    for i in 0..((high[0] - low[0]) / step).ceil() as usize {
        for j in 0..((high[1] - low[1]) / step).ceil() as usize {
            let p = [low[0] + (i as f32 + 0.5) * step, low[1] + (j as f32 + 0.5) * step];
            if inside(p, &ring) {
                out[0] += 1.0;
                match c.at(p) { b'x' | b'r' => out[1] += 1.0, b'h' => out[2] += 1.0, b'b' => out[3] += 1.0, _ => {} }
            }
        }
    }
    out
}

/// Streets sorted into squares, to list those beside a lot.
struct Streets<'a> {
    all: &'a [Street],
    cells: HashMap<[i64; 2], Vec<usize>>,
}

impl<'a> Streets<'a> {
    fn new(all: &'a [Street]) -> Streets<'a> {
        let mut cells: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
        let class = |c: &str| matches!(c, "trunk" | "primary" | "secondary" | "tertiary" | "residential" | "unclassified" | "living_street");
        for (i, s) in all.iter().enumerate().filter(|s| class(&s.1.class)) {
            for w in s.line.windows(2) {
                let [low, high] = frame(w, 0.0).map(|p| p.map(|v| (v * 4.0).floor() as i64));
                for x in low[0]..=high[0] {
                    for y in low[1]..=high[1] {
                        cells.entry([x, y]).or_default().push(i);
                    }
                }
            }
        }
        cells.values_mut().for_each(|c| c.dedup());
        Streets { all, cells }
    }

    fn near(&self, ring: &[[f64; 2]]) -> Vec<&'a Street> {
        let [low, high] = frame(ring, CLOSE).map(|p| p.map(|v| (v * 4.0).floor() as i64));
        let mut all: Vec<usize> = (low[0]..=high[0]).flat_map(|x| (low[1]..=high[1]).map(move |y| [x, y])).filter_map(|c| self.cells.get(&c)).flatten().copied().collect();
        all.sort_unstable();
        all.dedup();
        all.into_iter().map(|i| &self.all[i]).collect()
    }
}

/// The parts of a line inside a rectangle.
fn cut(line: &[[f64; 2]], [low, high]: [[f64; 2]; 2]) -> Vec<Vec<[f64; 2]>> {
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    for w in line.windows(2) {
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for k in 0..2 {
            let step = w[1][k] - w[0][k];
            let [a, b] = [low[k], high[k]].map(|v| (v - w[0][k]) / step);
            if step == 0.0 {
                if w[0][k] < low[k] || w[0][k] > high[k] {
                    to = -1.0;
                }
            } else {
                from = from.max(a.min(b));
                to = to.min(a.max(b));
            }
        }
        if from >= to {
            continue;
        }
        let at = |t: f64| [0, 1].map(|k| w[0][k] + t * (w[1][k] - w[0][k]));
        match out.last_mut() {
            Some(l) if from == 0.0 && l.last() == Some(&w[0]) => l.push(at(to)),
            _ => out.push(vec![at(from), if to == 1.0 { w[1] } else { at(to) }]),
        }
    }
    out
}

/// One line for each lot, as the game reads it.
fn line(e: &Empty, streets: &Streets) -> String {
    let at = middle(&e.ring).map(|v| (v * 1000.0).round() / 1000.0);
    let text = |l: &[[f64; 2]]| l.iter().map(|p| format!("{:.1} {:.1}", (p[0] - at[0]) * 1000.0, (p[1] - at[1]) * 1000.0)).collect::<Vec<_>>().join(" ");
    let box_ = frame(&e.ring, CLOSE);
    let mut near: Vec<(&str, Vec<[f64; 2]>)> = streets.near(&e.ring).into_iter().flat_map(|s| cut(&s.line, box_).into_iter().map(|l| (s.name.as_str(), l))).collect();
    // A street that the map holds in pieces is one street all the same.
    let mut k = 0;
    while k < near.len() {
        let end = |l: &[[f64; 2]]| [l[0], l[l.len() - 1]];
        let mine = end(&near[k].1);
        let next = (k + 1..near.len()).find_map(|j| { let other = end(&near[j].1); (near[j].0 == near[k].0).then(|| (0..4).find(|c| far(mine[c / 2], other[c % 2]) < 1e-4)).flatten().map(|c| (j, c)) });
        match next {
            Some((j, c)) => {
                let mut other = near.remove(j).1;
                let mut line = std::mem::take(&mut near[k].1);
                if c / 2 == 0 {
                    line.reverse();
                }
                if c % 2 == 1 {
                    other.reverse();
                }
                line.extend(&other[1..]);
                near[k].1 = line;
            }
            None => k += 1,
        }
    }
    let near: Vec<String> = near.iter().map(|(name, l)| format!("{}:{}", name.trim(), text(l))).collect();
    let id: String = e.id.chars().map(|c| if c == ',' || c.is_whitespace() { ' ' } else { c }).collect();
    format!("{},{},{:.4},{:.3},{:.3},{},{}", id.trim(), if e.shops { "shops" } else { "homes" }, size(&e.ring) / 1e4, at[0], at[1], text(&e.ring), near.join("|"))
}

/// The list of lots of a city, as the game reads it, whom to thank for it, and where the lots come from.
pub(super) fn list(web: &ureq::Agent, atlas: &Atlas, town: &Town, city: &CityData, say: Say) -> Result<(String, String, Source), String> {
    let flat = Flat { middle: city.middle };
    let part = format!("{}.{}", town.country[0], town.region[0]);
    let known = Rules::usual().parcels.iter().find(|k| k.at.iter().any(|a| *a == town.country[0] || *a == part));
    let squares = squares(city, if known.is_some_and(|k| k.shapes.is_some()) { SQUARES / 4 } else { SQUARES });
    let areas: Vec<Bounds> = squares.iter().map(|s| flat.bounds(s.map(|v| v - SQUARE / 2.0 - CLOSE), s.map(|v| v + SQUARE / 2.0 + CLOSE))).collect();
    say("Looking at the busiest parts of the town");
    let (g, found) = std::thread::scope(|s| {
        let found = s.spawn(|| if known.is_some() { Vec::new() } else { search(web, town) });
        (ground(atlas, flat, &areas), found.join().unwrap_or_default())
    });
    let g = g?;
    let streets = Streets::new(&g.streets);
    let shops = Near::new(&g.shops);
    let quick = web::hasty();

    let mut lots: Vec<Empty> = Vec::new();
    let mut credits: Vec<String> = Vec::new();
    let mut left = squares.clone();
    let town = squares.iter().filter(|s| busy(&g, **s).is_some()).count();
    // Maps that turned out to be of no use.
    let mut bad: Vec<String> = Vec::new();
    // A town can lie in several counties, and each has a map of its own.
    for _ in 0..4 {
        let Some(spot) = left.iter().find_map(|&s| busy(&g, s)) else { break };
        say("Looking for a map of its lots");
        let records = match known {
            Some(_) if !bad.is_empty() => None,
            Some(k) if k.shapes.is_some() => Some(Records { url: k.url.clone(), credit: k.credit.clone(), id: String::new(), tell: Vec::new(), worth: false, only: String::new(), shapes: k.shapes }),
            Some(k) => try_out(web, &k.url, &k.credit, flat, spot, &g).map(|r| r.1),
            None => {
                let found: Vec<_> = found.iter().filter(|f| !bad.iter().any(|b| b.starts_with(&f.0))).cloned().collect();
                best(&quick, &found, flat, spot, &g)
            }
        };
        let Some(r) = records.filter(|r| !credits.contains(&r.credit)) else { break };
        say(&format!("Reading the lots: {}", r.credit));
        let (more, covered) = match real(web, &r, flat, city, &left, &g, &streets, &shops, say) {
            Ok(m) if !m.0.is_empty() => m,
            nothing => {
                eprintln!("{}: {}", r.credit, nothing.err().as_deref().unwrap_or("no empty lots"));
                bad.push(r.url);
                continue;
            }
        };
        credits.push(r.credit.clone());
        left.retain(|s| busy(&g, *s).is_some() && !covered.contains(s));
        lots.extend(more);
        if left.len() * 4 < town {
            break;
        }
    }
    // Those with room for a project.
    let good = |lots: &[Empty]| {
        let lines: Vec<String> = lots.iter().map(|e| line(e, &streets)).collect();
        let mut lines: Vec<(u64, String)> = lines.into_par_iter().filter_map(|l| { let lot = city.lot(&l)?; crate::site::lots::room(&lot).then_some((lot.key, l)) }).collect();
        // Too many are thinned out evenly, the same way every time.
        lines.sort_unstable();
        lines.dedup_by_key(|l| l.0);
        lines.truncate(MOST);
        lines
    };
    let mut lines = good(&lots);
    let mut source = Source::new(EMPTY, &credits.join(", "), Sure::Counted);
    // Open ground stands in where nobody shows most of the lots, and in a large town that is full.
    let unknown = credits.is_empty() || left.len() * 2 > town;
    if unknown || (lines.len() as f64) < (super::whole(&city.zones, |z| z.people) / 5000.0).min(ENOUGH) {
        let why = if unknown { "No map of the real lots was found" } else { "Hardly a real lot is empty" };
        say(&format!("{why}, so open ground stands in"));
        let open = good(&web::several(&squares, 4, |&s| open(&g, s, city, &streets, &shops)).into_iter().flatten().collect::<Vec<_>>());
        if unknown || open.len() > lines.len() {
            // Real lots keep the number they have in the records, and these get one.
            lines = open.into_iter().enumerate().map(|(k, (key, l))| (key, format!("{}{}", k + 1, &l[l.find(',').unwrap_or(0)..]))).collect();
            source = Source::new(EMPTY, &format!("{why}, so these are open ground beside the streets"), Sure::Guess);
            credits.clear();
        }
    }
    let text: String = std::iter::once("id,use,hectares,x,y,outline,streets".to_owned()).chain(lines.into_iter().map(|l| l.1)).map(|l| l + "\n").collect();
    let map = "Overture Maps Foundation, OpenStreetMap contributors".to_owned();
    credits.push(map);
    Ok((text, credits.join(", "), source))
}

/// Number the parts of a picture that hang together, and count their cells. Nothing has the number 0.
fn parts(n: usize, free: impl Fn(usize) -> bool, same: impl Fn(usize, usize) -> bool) -> (Vec<u32>, Vec<usize>) {
    let (mut part, mut sizes, mut next) = (vec![0; n * n], vec![0], Vec::new());
    for k in 0..n * n {
        if part[k] > 0 || !free(k) {
            continue;
        }
        let id = sizes.len();
        sizes.push(0);
        part[k] = id as u32;
        next.push(k);
        while let Some(k) = next.pop() {
            sizes[id] += 1;
            for s in beside(n, k) {
                if part[s] == 0 && free(s) && same(k, s) {
                    part[s] = id as u32;
                    next.push(s);
                }
            }
        }
    }
    (part, sizes)
}

/// The cells left, right, below and above a cell of a square picture.
fn beside(n: usize, k: usize) -> impl Iterator<Item = usize> {
    [(k % n > 0).then(|| k - 1), (k % n + 1 < n).then(|| k + 1), (k >= n).then(|| k - n), (k + n < n * n).then(|| k + n)].into_iter().flatten()
}

/// Metres from each cell to the nearest one that is taken, found in one pass forward and one back.
fn away(c: &Cover) -> Vec<f32> {
    let n = c.cells as i64;
    let mut out: Vec<f32> = c.kinds.iter().map(|k| if matches!(k, b'x' | b'r') { 0.0 } else { 1e6 }).collect();
    for (back, steps) in [(false, [(-1, 0), (0, -1), (-1, -1), (1, -1)]), (true, [(1, 0), (0, 1), (1, 1), (-1, 1)])] {
        for k in 0..n * n {
            let k = if back { n * n - 1 - k } else { k };
            for (dx, dy) in steps {
                let (x, y) = (k % n + dx, k / n + dy);
                if x >= 0 && y >= 0 && x < n && y < n {
                    let by = out[(y * n + x) as usize] + if dx != 0 && dy != 0 { 1.4 * CELL } else { CELL };
                    out[k as usize] = out[k as usize].min(by);
                }
            }
        }
    }
    out
}

/// The outer edge of the cells with one number, in metres from the middle of the picture.
fn edge(n: usize, part: &[u32], cells: &[usize]) -> Vec<Point> {
    let mut next: BTreeMap<[usize; 2], Vec<[usize; 2]>> = BTreeMap::new();
    let mine = |x: i64, y: i64, id: u32| x >= 0 && y >= 0 && x < n as i64 && y < n as i64 && part[y as usize * n + x as usize] == id;
    for &k in cells {
        let (x, y, id) = (k % n, k / n, part[k]);
        let (i, j) = (x as i64, y as i64);
        for (free, from, to) in [(!mine(i, j - 1, id), [x, y], [x + 1, y]), (!mine(i + 1, j, id), [x + 1, y], [x + 1, y + 1]), (!mine(i, j + 1, id), [x + 1, y + 1], [x, y + 1]), (!mine(i - 1, j, id), [x, y + 1], [x, y])] {
            if free {
                next.entry(from).or_default().push(to);
            }
        }
    }
    let mut best: Vec<Point> = Vec::new();
    let half = n as f32 * CELL / 2.0;
    while let Some(&start) = next.keys().next() {
        let mut ring = vec![start];
        let mut at = start;
        while let Some(all) = next.get_mut(&at) {
            let to = all.pop().expect("empty ones are taken away");
            if all.is_empty() {
                next.remove(&at);
            }
            at = to;
            if at == start {
                break;
            }
            ring.push(at);
        }
        let ring: Vec<Point> = ring.into_iter().map(|p| p.map(|v| v as f32 * CELL - half)).collect();
        if area(&ring).abs() > area(&best).abs() {
            best = ring;
        }
    }
    best
}

/// Open ground beside the streets in one square.
fn open(g: &Ground, square: [f64; 2], city: &CityData, streets: &Streets, shops: &Near) -> Vec<Empty> {
    let rules = &Rules::usual().open;
    let c = picture(g, square, true);
    let n = c.cells;
    let (away, half) = (away(&c), rules.narrow / 2.0);
    let (whole, sizes) = parts(n, |k| away[k] > half, |_, _| true);
    // Whatever is much larger than a lot is cut into blocks.
    let large = (1.5 * rules.block * rules.block / CELL / CELL) as usize;
    let block = |k: usize| [k % n, k / n].map(|v| (v as f32 * CELL / rules.block) as usize);
    let (mut part, _) = parts(n, |k| whole[k] > 0, |a, b| sizes[whole[a] as usize] < large || block(a) == block(b));
    // They reach as far as the ground is free.
    let mut rim: Vec<usize> = (0..n * n).filter(|&k| part[k] > 0).collect();
    for _ in 0..(half / CELL) as usize {
        let mut next = Vec::new();
        for k in rim {
            for s in beside(n, k) {
                if part[s] == 0 && away[s] > 0.0 {
                    part[s] = part[k];
                    next.push(s);
                }
            }
        }
        rim = next;
    }
    let mut cells: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    (0..n * n).filter(|&k| part[k] > 0).for_each(|k| cells.entry(part[k]).or_default().push(k));
    let mut out = Vec::new();
    for cells in cells.into_values() {
        let m2 = cells.len() as f32 * CELL * CELL;
        if !(SIZES[0]..SIZES[1]).contains(&(m2 as f64)) {
            continue;
        }
        let ring = simple(&edge(n, &part, &cells), 1.2 * CELL);
        // Something stands in the middle of it.
        if area(&ring).abs() > 1.05 * m2 {
            continue;
        }
        let ring: Vec<[f64; 2]> = ring.iter().map(|p| [0, 1].map(|k| square[k] + p[k] as f64 / 1000.0)).collect();
        let at = middle(&ring);
        let near = streets.near(&ring);
        if !near.is_empty() && inside_town(at, city) {
            let [all, _, home, trade] = on(&c, square, &ring);
            let id = at.map(|v| format!("{:05.0}", (v + 500.0) * 100.0)).join("-");
            out.push(Empty { id, shops: for_shops(&ring, home / all.max(1.0), trade / all.max(1.0), &near, shops), ring });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_services_on_the_web_are_asked() {
        assert_eq!(public("http://gis.example.gov:6443/arcgis/rest/services/Lots/MapServer").as_deref(), Some("https://gis.example.gov:6443/arcgis/rest/services/Lots/MapServer"));
        for no in ["https://192.168.0.1/rest", "http://localhost:6080/arcgis", "https://printer.local/x", "https://[::1]/x", "ftp://example.gov/x", "https://example.gov@10.0.0.1/x", "https://example.gov@printer/x"] {
            assert_eq!(public(no), None, "{no}");
        }
    }

    #[test]
    fn the_game_learns_what_the_records_call_a_lot_that_is_built_on() {
        // A code that tells little, a word, and what the building is worth.
        let lot = |k: usize, code: &str, word: &str, worth: usize| Parcel { id: k.to_string(), ring: Vec::new(), about: vec![code.into(), word.into(), worth.to_string()] };
        // The map shows no building on the last ten of the free ones, but the records know better.
        let built: Vec<Parcel> = (0..60).map(|k| lot(k, "B", if k % 9 == 0 { "" } else { "single family" }, 90_000 + k)).collect();
        let free: Vec<Parcel> = (0..50).map(|k| lot(k, ["A", "B"][k % 2], if k < 40 { "Vacant land" } else { "Single Family" }, if k < 40 { 0 } else { 70_000 + k })).collect();
        let says = learn(&free.iter().collect::<Vec<_>>(), &built);
        assert_eq!(says, (0..50).map(|k| k >= 40).collect::<Vec<_>>());
        // Records that say nothing of use change nothing.
        let same: Vec<Parcel> = (0..50).map(|k| lot(k, "A", "", 7)).collect();
        assert!(learn(&same.iter().collect::<Vec<_>>(), &same).iter().all(|b| !b));
        assert!(learn(&[], &built).is_empty());
    }

    /// Streets in blocks of 200 metres. The west is built up, and there is a park in the northeast.
    #[test]
    fn open_ground_is_found_beside_streets_but_not_among_buildings_or_in_parks() {
        let city = CityData::read(include_str!("../../tests/found/oakfield-xx/city.json")).unwrap();
        let lines = || (-10..=10).map(|k| k as f64 * 0.2);
        let street = |line: [[f64; 2]; 2]| Street { name: "Mill Street".into(), class: "residential".into(), line: line.to_vec() };
        let ring = |[w, s, e, n]: [f64; 4]| vec![[w, s], [e, s], [e, n], [w, n]];
        let g = Ground {
            streets: lines().flat_map(|v| [street([[v, -2.0], [v, 2.0]]), street([[-2.0, v], [2.0, v]])]).collect(),
            buildings: (0..50 * 100).map(|k| ([-2.0 + 0.04 * (k % 50) as f64 + 0.02, -2.0 + 0.04 * (k / 50) as f64 + 0.02], [0.012, 0.012])).collect(),
            shops: vec![[1.0, -1.0]; 5],
            uses: vec![("park".into(), vec![ring([0.0, 0.0, 2.0, 2.0])]), ("residential".into(), vec![ring([0.0, -2.0, 1.0, 0.0])])],
        };
        let (streets, shops) = (Streets::new(&g.streets), Near::new(&g.shops));
        let lots = open(&g, [0.0, 0.0], &city, &streets, &shops);
        assert!(lots.len() > 40, "only {}", lots.len());
        for l in &lots {
            let [x, y] = middle(&l.ring);
            assert!(x > 0.0 && y < 0.0, "a lot at {x}, {y}");
            assert!((SIZES[0]..SIZES[1]).contains(&size(&l.ring)));
            // The rest of the game can read it, and there is a way in.
            let read = city.lot(&line(l, &streets)).expect("a line of the list");
            assert!(!read.streets.is_empty() && (read.hectares * 1e4 - size(&l.ring)).abs() < 1.0);
        }
        assert!(lots.iter().any(|l| l.shops) && lots.iter().any(|l| !l.shops));
        assert!(lots.iter().filter(|l| l.shops).all(|l| far(middle(&l.ring), [1.0, -1.0]) < 0.5), "shops go where shops are");
    }
}
