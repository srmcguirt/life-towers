//! The real surroundings of any empty lot: downloaded the first time somebody plans to build there,
//! and kept from then on. Whatever changes in the real world later, the kept copy stays as it was.
//!
//! None of this reaches the simulation. It only decides what is drawn around the lot, so a game
//! goes the same way with or without it.

use std::path::{Path, PathBuf};

use super::heights;
use super::lots::Ground;
use super::map::{self, Building, Cover, Point, Road, Shop, SiteMap, Stream, area, inside};
use super::overture::{self, Feature, Raw, Shape};
use crate::city::CityData;
use crate::rng::philox2;

/// Half the width of the map in metres, and the fineness of what covers the ground.
const HALF: f32 = 1500.0;
const STEP: f32 = 10.0;
/// Heights along one side of the map.
const CELLS: usize = (2.0 * HALF / STEP) as usize;
/// Keeps the trees apart from every other use of chance.
const TREES: u64 = 0x7ee5;
const CREDIT: &str = "OpenStreetMap contributors, Overture Maps Foundation, ESA WorldCover";

/// From longitude and latitude to metres from the middle of a lot, on the same flat map as the lot's
/// own outline, and back.
#[derive(Clone, Copy)]
struct Flat {
    middle: [f64; 2],
    at: [f64; 2],
}

impl Flat {
    fn scale(&self) -> [f64; 2] {
        [111.32 * self.middle[0].to_radians().cos(), 110.95]
    }

    fn point(&self, p: [f64; 2]) -> Point {
        let k = self.scale();
        [((p[0] - self.middle[1]) * k[0] - self.at[0]) as f32 * 1000.0, ((p[1] - self.middle[0]) * k[1] - self.at[1]) as f32 * 1000.0]
    }

    /// The way back: longitude and latitude.
    fn place(&self, p: Point) -> [f64; 2] {
        let k = self.scale();
        [self.middle[1] + (self.at[0] + p[0] as f64 / 1000.0) / k[0], self.middle[0] + (self.at[1] + p[1] as f64 / 1000.0) / k[1]]
    }

    fn bounds(&self) -> overture::Bounds {
        let (k, h) = (self.scale(), HALF as f64 / 1000.0);
        let lon = |x: f64| self.middle[1] + x / k[0];
        let lat = |y: f64| self.middle[0] + y / k[1];
        [lon(self.at[0] - h), lat(self.at[1] - h), lon(self.at[0] + h), lat(self.at[1] + h)]
    }
}

fn file(home: &Path, city: &str, lot: &str) -> PathBuf {
    let safe = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect::<String>();
    home.join(safe(city)).join("around").join(format!("{}.json", safe(lot)))
}

/// The copy that was kept, if there is one.
pub fn kept(home: &Path, city: &str, lot: &Ground) -> Option<SiteMap> {
    let text = std::fs::read_to_string(file(home, city, &lot.id)).ok()?;
    let mut map: SiteMap = serde_json::from_str(&text).ok()?;
    // The lot itself comes from the list of lots, which may have been made again since.
    map.plot.clone_from(&lot.ring);
    Some(map)
}

/// The surroundings of a lot: the kept copy, or else a new one from the web, which is then kept.
pub fn find(home: &Path, city: &str, lot: &Ground) -> Result<SiteMap, String> {
    find_with(home, city, lot, overture::download, heights::download)
}

/// Are the heights of the ground known? Copies from before the game asked for them have none.
pub fn has_heights(map: &SiteMap) -> bool {
    map.ground.cells > 2
}

fn find_with(home: &Path, city: &str, lot: &Ground, download: impl Fn(overture::Bounds) -> Result<Raw, String>, heights: impl Fn(&[[f64; 2]]) -> Result<Vec<f32>, String> + Sync) -> Result<SiteMap, String> {
    let old = kept(home, city, lot);
    if let Some(map) = old.as_ref().filter(|m| has_heights(m)) {
        return Ok(map.clone());
    }
    let data = CityData::named(city).ok_or("an unknown city")?;
    let flat = Flat { middle: data.middle, at: lot.at };
    let mut spots = Vec::new();
    for r in 0..CELLS {
        spots.extend((0..CELLS).map(|c| flat.place(spot(r, c))));
    }
    let heights = || heights(&spots).inspect_err(|e| eprintln!("The heights of the ground are not here: {e}")).ok().filter(|h| h.len() == CELLS * CELLS);
    let (raw, heights) = if let Some(old) = &old {
        // Only the hills are missing, so there is nothing to gain without them.
        let Some(high) = heights() else { return Ok(old.clone()) };
        (download(flat.bounds()), Some(high))
    } else {
        std::thread::scope(|s| {
            let high = s.spawn(heights);
            (download(flat.bounds()), high.join().unwrap_or(None))
        })
    };
    let raw = match (raw, old) {
        (Ok(raw), _) => raw,
        // The old copy, without hills, is better than nothing.
        (Err(_), Some(old)) => return Ok(old),
        (Err(e), None) => return Err(e),
    };
    let map = SiteMap { middle: Some(data.middle), drive_left: data.drive_left, ..make(&raw, flat, lot, heights) };
    // A map without its hills is good for now, and the next game asks for them again.
    keep(&file(home, city, &lot.id), &map).unwrap_or_else(|e| eprintln!("The map around the lot could not be kept: {e}"));
    Ok(map)
}

/// Keep a copy of the land around a lot in another place too, such as a saved game. Only one without
/// hills is ever replaced, by one that has them.
pub fn copy(home: &Path, city: &str, lot: &str, map: &SiteMap) -> std::io::Result<()> {
    let to = file(home, city, lot);
    let flat = || std::fs::read_to_string(&to).is_ok_and(|t| serde_json::from_str::<SiteMap>(&t).is_ok_and(|m| !has_heights(&m)));
    if to.exists() && !(has_heights(map) && flat()) { Ok(()) } else { keep(&to, map) }
}

/// Under another name first, so that nobody ever finds half a map.

fn keep(to: &Path, map: &SiteMap) -> std::io::Result<()> {
    std::fs::create_dir_all(to.parent().expect("a file in a folder"))?;
    let part = to.with_extension(format!("part{}", std::process::id()));
    std::fs::write(&part, serde_json::to_string(map)?)?;
    std::fs::rename(&part, to)
}

fn off(p: Point) -> bool {
    p[0].abs() > HALF || p[1].abs() > HALF
}

fn round(p: Point) -> Point {
    p.map(|v| (v * 10.0).round() / 10.0)
}

/// The middle of a square of the ground, in rows from the north-west corner.
fn spot(row: usize, column: usize) -> Point {
    [(column as f32 + 0.5) * STEP - HALF, HALF - (row as f32 + 0.5) * STEP]
}

/// The ground around a lot, from metres above the sea to metres above the lot. The water is made
/// smooth: a lake is level, and a river runs down with the land.
fn ground(mut high: Vec<f32>, water: &[(bool, Vec<Point>)], streams: &[Stream], lot: &Ground) -> map::Ground {
    let near = |k: usize, reach: i32| {
        let (r, c) = ((k / CELLS) as i32, (k % CELLS) as i32);
        (-reach..=reach).flat_map(move |i| (-reach..=reach).map(move |j| (r + i, c + j))).filter(|(r, c)| *r >= 0 && *c >= 0 && *r < CELLS as i32 && *c < CELLS as i32).map(|(r, c)| r as usize * CELLS + c as usize)
    };
    let middle = |mut v: Vec<f32>, part: f32| {
        v.sort_by(f32::total_cmp);
        v.get((v.len() as f32 * part) as usize).copied()
    };
    // Single wild points are mistakes.
    let was = high.clone();
    for (k, h) in high.iter_mut().enumerate() {
        let usual = middle(near(k, 1).map(|n| was[n]).collect(), 0.5).unwrap_or(0.0);
        if (*h - usual).abs() > 6.0 || !h.is_finite() {
            *h = usual;
        }
    }
    let cell = |p: Point| {
        let at = |v: f32| (v / STEP).clamp(0.0, CELLS as f32 - 1.0) as usize;
        at(HALF - p[1]) * CELLS + at(p[0] + HALF)
    };
    let along = |line: &[Point]| -> Vec<usize> {
        line.windows(2).flat_map(|w| {
            let n = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / 4.0).ceil().max(1.0);
            let (a, b) = (w[0], w[1]);
            (0..=n as usize).map(move |k| k as f32 / n).map(move |t| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])
        }).filter(|&p| !off(p)).map(cell).collect()
    };
    let mut wet = vec![false; high.len()];
    let bodies: Vec<(bool, Vec<usize>)> = water.iter().map(|(still, ring)| {
        let mut all = Cover { step: STEP, cells: CELLS, kinds: vec![b'.'; CELLS * CELLS] };
        all.paint(b'x', std::slice::from_ref(ring));
        let mut inner: Vec<usize> = (0..high.len()).filter(|&k| { let [x, y] = spot(k / CELLS, k % CELLS); all.at([x, y]) == b'x' }).collect();
        if inner.is_empty() {
            inner = along(ring);
        }
        (*still, inner)
    }).chain(streams.iter().map(|s| (false, along(&s.line)))).collect();
    bodies.iter().flat_map(|b| &b.1).for_each(|&k| wet[k] = true);
    // Off a coast the measurements go on along the bottom of the sea.
    let sea = middle((0..high.len()).filter(|&k| !wet[k]).map(|k| high[k]).collect(), 0.05).unwrap_or(0.0).min(0.0);
    for (k, h) in high.iter_mut().enumerate() {
        if wet[k] {
            *h = h.max(sea);
        }
    }
    // The lowest point nearby is the water and not its bank.
    let low: Vec<f32> = (0..high.len()).map(|k| if wet[k] { near(k, 1).map(|n| high[n]).fold(f32::MAX, f32::min).max(sea) } else { high[k] }).collect();
    // A lake keeps its height to itself, or a stream below its dam would run too high.
    let mut lake = vec![usize::MAX; high.len()];
    for (n, (_, cells)) in bodies.iter().enumerate().filter(|b| b.1.0) {
        cells.iter().for_each(|&k| lake[k] = n);
    }
    let smooth: Vec<f32> = (0..high.len()).map(|k| if wet[k] { let v: Vec<f32> = near(k, 4).filter(|&n| wet[n] && lake[n] == lake[k]).map(|n| low[n]).collect(); v.iter().sum::<f32>() / v.len() as f32 } else { high[k] }).collect();
    let mut out = smooth.clone();
    for (n, (still, cells)) in bodies.iter().enumerate() {
        let cells: Vec<usize> = cells.iter().copied().filter(|&k| lake[k] == if *still { n } else { usize::MAX }).collect();
        let all: Vec<f32> = cells.iter().map(|&k| smooth[k]).collect();
        let (Some(a), Some(b)) = (middle(all.clone(), 0.1), middle(all, 0.9)) else { continue };
        if *still || b - a < 0.6 {
            let level = middle(cells.iter().map(|&k| low[k]).collect(), 0.5).unwrap_or(a);
            cells.iter().for_each(|&k| out[k] = level);
        }
    }
    // Heights between two points are drawn from both, so the shore of the water is as high as the water.
    let done = out.clone();
    for k in 0..out.len() {
        if !wet[k] && let Some(n) = near(k, 1).filter(|&n| wet[n]).min_by(|&a, &b| done[a].total_cmp(&done[b])) {
            out[k] = out[k].max(done[n] + 0.3);
        }
    }
    let on: Vec<f32> = (0..out.len()).filter(|&k| inside(spot(k / CELLS, k % CELLS), &lot.ring)).map(|k| out[k]).collect();
    let zero = middle(on, 0.5).unwrap_or(out[CELLS / 2 * CELLS + CELLS / 2]);
    map::Ground { step: STEP, cells: CELLS, height: out.into_iter().map(|h| ((h - zero) * 10.0).round() / 10.0).collect() }
}

/// Turn what was downloaded into a map the game can draw.
fn make(raw: &Raw, flat: Flat, lot: &Ground, heights: Option<Vec<f32>>) -> SiteMap {
    let ring = |r: &Vec<[f64; 2]>| r.iter().map(|&p| flat.point(p)).collect::<Vec<Point>>();
    let areas = |all: &[Feature]| -> Vec<(String, Vec<Vec<Point>>)> {
        all.iter().filter_map(|f| if let Shape::Area(rings) = &f.shape { Some((if f.class.is_empty() { f.group.clone() } else { f.class.clone() }, rings.iter().map(ring).collect())) } else { None }).collect()
    };

    let buildings: Vec<Building> = raw.buildings.iter().filter_map(|f| if let Shape::Area(r) = &f.shape { building(f, ring(r.first()?)) } else { None }).collect();
    let roads: Vec<Road> = raw
        .roads
        .iter()
        .filter(|f| f.group == "road")
        .filter_map(|f| if let Shape::Line(l) = &f.shape { Some(Road { line: ring(l).into_iter().map(round).collect(), kind: f.class.clone(), name: f.name.clone(), lanes: None }) } else { None })
        .collect();
    let still = |kind: &str| !matches!(kind, "river" | "stream" | "canal" | "ditch" | "drain" | "drainage" | "fairway");
    let mut water: Vec<(bool, Vec<Point>)> = areas(&raw.water).into_iter().filter_map(|(kind, rings)| Some((still(&kind), pool(rings)?))).collect();
    water.sort_by(|a, b| area(&b.1).total_cmp(&area(&a.1)));
    // Streams that are drawn as a line. Without heights nobody knows where they would lie.
    let streams: Vec<Stream> = raw
        .water
        .iter()
        .filter(|_| heights.is_some())
        .filter_map(|f| {
            let wide = match (f.class.as_str(), f.group.as_str()) {
                ("river", _) | (_, "river") => 8.0,
                ("canal", _) | (_, "canal") => 7.0,
                ("stream" | "ditch" | "drain", _) | (_, "stream") => 5.0,
                _ => return None,
            };
            let Shape::Line(l) = &f.shape else { return None };
            let line: Vec<Point> = ring(l).into_iter().map(round).collect();
            // One that runs under or beside the lot was moved long ago, or will be.
            let edge: Vec<Point> = lot.ring.iter().chain(lot.ring.first()).copied().collect();
            let away = |w: &[Point]| {
                let n = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / 4.0).ceil().max(1.0);
                (0..=n as usize).map(|k| k as f32 / n).map(|t| [w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])]).all(|p| !inside(p, &lot.ring) && super::layout::along(p, &edge) >= 8.0)
            };
            line.windows(2).all(away).then_some(Stream { line, wide })
        })
        .collect();
    let ground = heights.map(|h| ground(h, &water, &streams, lot));
    let water: Vec<Vec<Point>> = water.into_iter().map(|w| w.1).collect();

    // The kinds are painted over each other, so the most telling comes last.
    let cells = (2.0 * HALF / STEP) as usize;
    let mut cover = Cover { step: STEP, cells, kinds: vec![b'.'; cells * cells] };
    for (kind, rings) in areas(&raw.cover).iter().chain(&areas(&raw.uses)).chain(&areas(&raw.land)) {
        if let Some(k) = Cover::kind(kind) {
            cover.paint(k, rings);
        }
    }
    let woods = |p: Point| cover.at(p) == b'f';
    // Trees keep off roofs, roads and water.
    let mut busy = Cover { step: 4.0, cells: (2.0 * HALF / 4.0) as usize, kinds: vec![b'.'; ((2.0 * HALF / 4.0) as usize).pow(2)] };
    for ring in buildings.iter().map(|b| &b.outline).chain(&water) {
        busy.paint(b'x', std::slice::from_ref(ring));
        ring.iter().for_each(|&p| busy.set(p, b'x'));
    }
    for s in &streams {
        for w in s.line.windows(2) {
            let n = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / 3.0).ceil().max(1.0);
            (0..=n as usize).map(|k| k as f32 / n).for_each(|t| busy.set([w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])], b'x'));
        }
    }
    for r in &roads {
        for w in r.line.windows(2) {
            let n = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / 3.0).ceil().max(1.0);
            for k in 0..=n as usize {
                let t = k as f32 / n;
                let p = [w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])];
                for (dx, dy) in [(0.0, 0.0), (5.0, 0.0), (-5.0, 0.0), (0.0, 5.0), (0.0, -5.0)] {
                    busy.set([p[0] + dx, p[1] + dy], b'x');
                }
            }
        }
    }
    let mut trees: Vec<[f32; 3]> = Vec::new();
    let mut plant = |p: Point, high: f32| {
        if !off(p) && busy.at(p) != b'x' && !inside(p, &lot.ring) {
            let p = round(p);
            trees.push([p[0], p[1], (high * 10.0).round() / 10.0]);
        }
    };
    let luck = |k: u64| {
        let (a, b) = philox2(0, k, 0, TREES);
        [a as u32, (a >> 32) as u32, b as u32].map(|v| v as f32 / u32::MAX as f32)
    };
    for (k, f) in raw.land.iter().enumerate() {
        if let Shape::Point(p) = f.shape
            && f.class == "tree"
        {
            plant(flat.point(p), f.height.map_or(7.0 + 5.0 * luck(1 << 40 | k as u64)[0], |h| h as f32));
        }
    }
    // Nobody has mapped the trees in a wood one by one, so they stand where there is wood, farther
    // apart where they are farther away.
    for (near, far, gap) in [(0.0, 430.0, 9.0), (430.0, 900.0, 13.0), (900.0, 2200.0f32, 17.0f32)] {
        let n = (2.0 * HALF / gap) as u64;
        for k in 0..n * n {
            let [a, b, c] = luck((gap as u64) << 32 | k);
            let p = [((k % n) as f32 + a) * gap - HALF, ((k / n) as f32 + b) * gap - HALF];
            if (near..far).contains(&p[0].hypot(p[1])) && woods(p) {
                plant(p, 9.0 + 10.0 * c);
            }
        }
    }

    // Shops people could look for, and only where the map is sure.
    let places = raw
        .places
        .iter()
        .filter(|f| f.sure.is_none_or(|s| s > 0.75))
        .filter_map(|f| if let (Shape::Point(p), Some(name)) = (&f.shape, &f.name) { Some(Shop { name: name.clone(), what: f.class.clone(), at: round(flat.point(*p)) }) } else { None })
        .filter(|s| !off(s.at) && !inside(s.at, &lot.ring))
        .collect();

    SiteMap {
        name: String::new(),
        middle: None,
        drive_left: false,
        water_level: Vec::new(),
        half: HALF,
        near: HALF,
        plot: lot.ring.clone(),
        buildings,
        roads,
        water,
        streams,
        water_in_ground: ground.is_some(),
        places,
        trees,
        credit: if ground.is_some() { format!("{CREDIT}, {}", heights::CREDIT) } else { CREDIT.to_owned() },
        ground: ground.unwrap_or_else(|| map::Ground { step: HALF, cells: 2, height: vec![0.0; 4] }),
        release: raw.release.clone(),
        cover: Some(cover),
    }
}

/// A building whose height may be known, or only its floors, or neither.
fn building(f: &Feature, mut outline: Vec<Point>) -> Option<Building> {
    if outline.len() > 1 && outline.first() == outline.last() {
        outline.pop();
    }
    outline.dedup();
    let size = area(&outline);
    if outline.len() < 3 || size.abs() < 12.0 || outline.iter().any(|&p| off(p)) {
        return None;
    }
    if size < 0.0 {
        outline.reverse();
    }
    let size = size.abs();
    let known = f.height.or(f.floors.map(|n| 3.2 * n + 1.0)).filter(|h| *h > 2.0).map(|h| h as f32);
    let ridge = known.unwrap_or(if size < 400.0 { 5.0 } else { 6.5 });
    let kind = match (f.class.as_str(), f.group.as_str()) {
        ("", "education") => "school",
        ("", "religious") => "church",
        ("", group) => group,
        (class, _) => class,
    };
    // Small low buildings have pitched roofs, as houses do.
    let pitched = size < 420.0 && ridge < 12.0 && !matches!(kind, "commercial" | "retail" | "industrial");
    let eaves = if pitched { ridge - (0.35 * ridge).min(2.6) } else { ridge };
    let r = |v: f32| (v * 10.0).round() / 10.0;
    Some(Building { outline: outline.into_iter().map(round).collect(), eaves: r(eaves), ridge: r(ridge), kind: kind.to_owned(), name: f.name.clone(), scanned: f.height.is_some() })
}

/// One outline for a lake with its islands, cut off at the edge of the map.
fn pool(rings: Vec<Vec<Point>>) -> Option<Vec<Point>> {
    let mut rings = rings.into_iter().map(|r| thin(&cut(r))).filter(|r| r.len() > 2 && area(r).abs() > 30.0);
    let mut out = rings.next()?;
    if area(&out) < 0.0 {
        out.reverse();
    }
    for mut island in rings {
        if area(&island) > 0.0 {
            island.reverse();
        }
        // Reach each island along the shortest line from the shore, there and back.
        let far = |a: Point, b: Point| (a[0] - b[0]).hypot(a[1] - b[1]);
        let (_, i, j) = (0..out.len()).flat_map(|i| (0..island.len()).map(move |j| (i, j))).map(|(i, j)| (far(out[i], island[j]), i, j)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        let way: Vec<Point> = island[j..].iter().chain(&island[..=j]).copied().chain([out[i]]).collect();
        out.splice(i + 1..i + 1, way);
    }
    Some(out.into_iter().map(round).collect())
}

/// The part of an outline that is on the map.
fn cut(mut ring: Vec<Point>) -> Vec<Point> {
    if ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    for (axis, sign) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0f32)] {
        let over = |p: &Point| p[axis] * sign - HALF;
        let mut kept = Vec::with_capacity(ring.len());
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            let (u, v) = (over(&a), over(&b));
            if u <= 0.0 {
                kept.push(a);
            }
            if (u <= 0.0) != (v <= 0.0) {
                let t = u / (u - v);
                kept.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
            }
        }
        ring = kept;
    }
    ring
}

/// Leaves out points that lie closer than a metre and a half to the one before.
fn thin(ring: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for &p in ring {
        if out.last().is_none_or(|q| (p[0] - q[0]).hypot(p[1] - q[1]) > 1.5) {
            out.push(p);
        }
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::{City, Lot, LotUse};
    use crate::site::{Holding, Plan, Site};

    fn square(flat: Flat, x: f64, y: f64, side: f64) -> Vec<[f64; 2]> {
        let k = flat.scale();
        [[0.0, 0.0], [side, 0.0], [side, side], [0.0, side], [0.0, 0.0]].map(|d| [flat.middle[1] + (flat.at[0] + (x + d[0]) / 1000.0) / k[0], flat.middle[0] + (flat.at[1] + (y + d[1]) / 1000.0) / k[1]]).to_vec()
    }

    fn feature(shape: Shape, group: &str, class: &str) -> Feature {
        Feature { shape, group: group.into(), class: class.into(), name: None, height: None, floors: None, sure: None }
    }

    fn level(spots: &[[f64; 2]]) -> Result<Vec<f32>, String> {
        Ok(vec![12.0; spots.len()])
    }

    fn lot() -> Lot {
        let site = Site::deep_creek();
        let data = CityData::named(&site.city).unwrap();
        let at = data.local(site.at);
        let ring = vec![[0.0, 9.0], [70.0, 9.0], [70.0, 105.0], [0.0, 105.0]];
        Lot { id: "a/lot".into(), key: 3, used_for: LotUse::Homes, hectares: 0.672, at, zone: data.zone_at(at), ring, streets: vec![("Test St".into(), vec![[-200.0, 0.0], [200.0, 0.0]])], taken: None }
    }

    fn ground() -> Ground {
        let slug = &Site::deep_creek().city;
        Site::on_lot(slug, &City::new(CityData::named(slug).unwrap(), 1), &lot()).unwrap().lot.unwrap()
    }

    fn raw(flat: Flat, high: f64) -> Raw {
        let mut tower = feature(Shape::Area(vec![square(flat, 200.0, 0.0, 30.0)]), "commercial", "");
        tower.height = Some(high);
        let house = feature(Shape::Area(vec![square(flat, -100.0, -60.0, 10.0)]), "residential", "house");
        let lake = feature(Shape::Area(vec![square(flat, 300.0, 300.0, 100.0), square(flat, 340.0, 340.0, 20.0)]), "lake", "lake");
        // A wood that goes on past the edge of the map, with a clearing.
        let wood = feature(Shape::Area(vec![square(flat, -3000.0, 100.0, 2900.0), square(flat, -400.0, 300.0, 100.0)]), "forest", "");
        let road = feature(Shape::Line(square(flat, -500.0, 0.0, 1000.0)[..2].to_vec()), "road", "residential");
        let rail = feature(road.shape.clone(), "rail", "");
        Raw { release: format!("{high}"), buildings: vec![tower, house], roads: vec![road, rail], water: vec![lake], cover: vec![wood], ..Raw::default() }
    }

    #[test]
    fn a_download_becomes_a_map_in_metres_from_the_lot() {
        let lot = ground();
        let flat = Flat { middle: CityData::named(&Site::deep_creek().city).unwrap().middle, at: lot.at };
        let m = make(&raw(flat, 25.0), flat, &lot, None);
        let near = |p: Point, q: Point| (p[0] - q[0]).abs() < 0.6 && (p[1] - q[1]).abs() < 0.6;
        assert_eq!((m.buildings.len(), m.roads.len(), m.water.len()), (2, 1, 1));
        assert!(near(m.buildings[0].outline[0], [200.0, 0.0]) && area(&m.buildings[0].outline) > 0.0);
        assert!(m.buildings[0].scanned && m.buildings[0].ridge == 25.0 && m.buildings[0].eaves == 25.0);
        assert!(!m.buildings[1].scanned && m.buildings[1].eaves < m.buildings[1].ridge);
        assert!(near(m.roads[0].line[1], [500.0, 0.0]));
        // The island is not water.
        assert!(inside([310.0, 310.0], &m.water[0]) && !inside([350.0, 350.0], &m.water[0]));
        // Trees stand in the wood and nowhere else, and always in the same places.
        assert!(m.trees.len() > 1000);
        assert!(m.trees.iter().all(|t| t[0] < -99.0 && t[1] > 99.0 && !(-389.0..-311.0).contains(&t[0]) | !(311.0..389.0).contains(&t[1])));
        assert_eq!(m.trees, make(&raw(flat, 25.0), flat, &lot, None).trees);
    }

    /// Real data that changes later must not reach a project that has begun.
    #[test]
    fn newer_data_does_not_change_a_lot_that_is_being_built_on() {
        let home = std::env::temp_dir().join(format!("life-towers-around-{}", std::process::id()));
        let site = Site::deep_creek();
        let (mut holding, mut village) = Holding::begin(site, 5);
        holding.list_lots(&village, vec![lot()]);
        let bought = holding.on_lot(&village, &lot()).unwrap();
        holding.start(&mut village, bought).unwrap();
        let ground = village.venture.site.lot.clone().unwrap();
        let data = CityData::named(&site.city).unwrap();
        let flat = Flat { middle: data.middle, at: ground.at };
        let first = find_with(&home, &site.city, &ground, |_| Ok(raw(flat, 25.0)), level).unwrap();
        let plan = Plan::default().sensible(village.venture.site);
        let (layout, people) = (plan.layout(village.venture.site), holding.city(&village).data.zones.iter().map(|z| z.people).sum::<f64>());

        // A year on, the lot has another shape, a tower next door has grown, and the list is new.
        let mut other = lot();
        other.ring[2] = [40.0, 60.0];
        holding.list_lots(&village, vec![other]);
        let later = find_with(&home, &site.city, village.venture.site.lot.as_ref().unwrap(), |_| panic!("it is here already"), level).unwrap();
        assert_eq!(serde_json::to_string(&first).unwrap(), serde_json::to_string(&later).unwrap());
        assert_eq!(village.venture.site.lot.as_ref(), Some(&ground));
        assert_eq!(plan.layout(village.venture.site), layout);
        assert_eq!(holding.city(&village).data.zones.iter().map(|z| z.people).sum::<f64>(), people);
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// In a country south of the equator where cars keep left, and at home, where they do not.
    #[test]
    fn a_map_knows_which_side_cars_drive_on_and_where_the_sun_is() {
        let home = std::env::temp_dir().join(format!("life-towers-abroad-{}", std::process::id()));
        for (slug, abroad) in [("auckland-nz", true), (Site::deep_creek().city.as_str(), false)] {
            let data = CityData::named(slug).unwrap();
            let lot = Lot { at: data.zones[0].at, zone: 0, ..lot() };
            let ground = Site::on_lot(slug, &City::new(data, 1), &lot).unwrap().lot.unwrap();
            let flat = Flat { middle: data.middle, at: ground.at };
            let map = find_with(&home, slug, &ground, |_| Ok(raw(flat, 25.0)), level).unwrap();
            assert_eq!((map.drive_left, map.southern(), data.southern()), (abroad, abroad, abroad), "{slug}");
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Heights are counted from the lot. A lake is level, a river runs down, the sea has no hole in it, and
    /// a single wild point is left out.
    #[test]
    fn water_lies_in_the_hills_around_a_lot() {
        let lot = ground();
        let box_ = |x: f32, y: f32, w: f32, h: f32| vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        let mut high: Vec<f32> = (0..CELLS * CELLS).map(|k| 40.0 + spot(k / CELLS, k % CELLS)[1] / 50.0).collect();
        for (k, h) in high.iter_mut().enumerate() {
            if spot(k / CELLS, k % CELLS)[0] < -1200.0 {
                *h = -30.0;
            }
        }
        high[150 * CELLS + 200] = 900.0;
        let water = [(true, box_(-1500.0, -1500.0, 300.0, 3000.0)), (true, box_(300.0, 300.0, 200.0, 200.0)), (false, box_(800.0, -1400.0, 40.0, 2800.0))];
        let g = super::ground(high, &water, &[Stream { line: vec![[1200.0, 1000.0], [1200.0, -1000.0]], wide: 4.0 }], &lot);
        let at = |x: f32, y: f32| g.height[((HALF - y) / STEP) as usize * CELLS + ((x + HALF) / STEP) as usize];
        assert!(at(35.0, 55.0).abs() < 0.3);
        assert_eq!(at(305.0, 305.0), at(495.0, 495.0));
        assert!(at(820.0, 1200.0) - at(820.0, -1200.0) > 40.0 && at(1200.0, 900.0) - at(1200.0, -900.0) > 30.0);
        assert!((at(-1400.0, 0.0) + 41.0).abs() < 1.5, "{}", at(-1400.0, 0.0));
        assert!(g.height.iter().all(|h| (-80.0..80.0).contains(h)));
    }

    /// Without heights the map is good for now, and is asked for again the next time.
    #[test]
    fn a_map_without_hills_is_only_for_now() {
        let home = std::env::temp_dir().join(format!("life-towers-flat-{}", std::process::id()));
        let (site, lot) = (Site::deep_creek(), ground());
        let flat = Flat { middle: CityData::named(&site.city).unwrap().middle, at: lot.at };
        let map = find_with(&home, &site.city, &lot, |_| Ok(raw(flat, 25.0)), |_| Err("no web".into())).unwrap();
        assert!(!has_heights(&map) && !has_heights(&kept(&home, &site.city, &lot).unwrap()));
        // It is replaced as soon as there are hills, and nothing else is downloaded before that.
        assert!(!has_heights(&find_with(&home, &site.city, &lot, |_| panic!("not needed"), |_| Err("no web".into())).unwrap()));
        assert!(!has_heights(&find_with(&home, &site.city, &lot, |_| Err("no web".into()), level).unwrap()));
        // So is the copy in a saved game, but never the other way around.
        let save = home.join("save");
        copy(&save, &site.city, &lot.id, &map).unwrap();
        assert!(has_heights(&find_with(&home, &site.city, &lot, |_| Ok(raw(flat, 25.0)), level).unwrap()));
        let hills = kept(&home, &site.city, &lot).unwrap();
        assert!(has_heights(&hills));
        for m in [&hills, &map] {
            copy(&save, &site.city, &lot.id, m).unwrap();
            assert!(has_heights(&kept(&save, &site.city, &lot).unwrap()));
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Below a dam the stream is as low as its valley, and the pond stays level.
    #[test]
    fn a_stream_below_a_pond_runs_in_its_valley() {
        let high: Vec<f32> = (0..CELLS * CELLS).map(|k| { let [x, y] = spot(k / CELLS, k % CELLS); if y > 300.0 { 100.0 } else { 94.0 + (y - 300.0) / 100.0 + x.abs().min(0.0) } }).collect();
        let pond = vec![[400.0, 300.0], [500.0, 300.0], [500.0, 400.0], [400.0, 400.0]];
        let g = super::ground(high, &[(true, pond)], &[Stream { line: vec![[450.0, 350.0], [450.0, -900.0]], wide: 5.0 }], &ground());
        let at = |x: f32, y: f32| g.height[((HALF - y) / STEP) as usize * CELLS + ((x + HALF) / STEP) as usize];
        assert_eq!(at(405.0, 395.0), at(455.0, 355.0));
        assert!(at(455.0, 355.0) - at(455.0, 275.0) > 5.0, "{} {}", at(455.0, 355.0), at(455.0, 275.0));
    }

    /// A ditch across the lot has only two points, and both are far from it.
    #[test]
    fn no_stream_runs_through_the_lot() {
        let lot = ground();
        let flat = Flat { middle: CityData::named(&Site::deep_creek().city).unwrap().middle, at: lot.at };
        let c = map::middle(&lot.ring);
        let mut raw = raw(flat, 25.0);
        raw.water.clear();
        for east in [0.0, 300.0] {
            let line = [[c[0] + east, c[1] - 400.0], [c[0] + east, c[1] + 400.0]].map(|p| flat.place(p)).to_vec();
            raw.water.push(Feature { group: "stream".into(), class: "ditch".into(), shape: Shape::Line(line), ..raw.roads[0].clone() });
        }
        let map = make(&raw, flat, &lot, Some(vec![5.0; CELLS * CELLS]));
        assert_eq!(map.streams.len(), 1);
        assert!(map.streams[0].line[0][0] > c[0] + 250.0);
    }

    #[test]
    fn a_failed_download_leaves_nothing_behind() {
        let home = std::env::temp_dir().join(format!("life-towers-nothing-{}", std::process::id()));
        assert!(find_with(&home, &Site::deep_creek().city, &ground(), |_| Err("no web".into()), level).is_err());
        assert!(!home.exists());
    }
}
