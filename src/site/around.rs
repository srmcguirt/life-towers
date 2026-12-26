//! The real surroundings of any empty lot: downloaded the first time somebody plans to build there,
//! and kept from then on. Whatever changes in the real world later, the kept copy stays as it was.
//!
//! None of this reaches the simulation. It only decides what is drawn around the lot, so a game
//! goes the same way with or without it.

use std::path::{Path, PathBuf};

use super::lots::Ground;
use super::map::{self, Building, Cover, Point, Road, Shop, SiteMap, area, inside};
use super::overture::{self, Feature, Raw, Shape};
use crate::city::CityData;
use crate::rng::philox2;

/// Half the width of the map in metres, and the fineness of what covers the ground.
const HALF: f32 = 1500.0;
const STEP: f32 = 10.0;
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
    find_with(home, city, lot, overture::download)
}

fn find_with(home: &Path, city: &str, lot: &Ground, download: impl Fn(overture::Bounds) -> Result<Raw, String>) -> Result<SiteMap, String> {
    if let Some(map) = kept(home, city, lot) {
        return Ok(map);
    }
    let data = CityData::named(city).ok_or("an unknown city")?;
    let flat = Flat { middle: data.middle, at: lot.at };
    let map = SiteMap { middle: Some(data.middle), drive_left: data.drive_left, ..make(&download(flat.bounds())?, flat, lot) };
    keep(&file(home, city, &lot.id), &map).unwrap_or_else(|e| eprintln!("The map around the lot could not be kept: {e}"));
    Ok(map)
}

/// Under another name first, so that nobody ever finds half a map.
/// Keep a copy of the land around a lot in another place too, such as a saved game.
pub fn copy(home: &Path, city: &str, lot: &str, map: &SiteMap) -> std::io::Result<()> {
    let to = file(home, city, lot);
    if to.exists() { Ok(()) } else { keep(&to, map) }
}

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

/// Turn what was downloaded into a map the game can draw.
fn make(raw: &Raw, flat: Flat, lot: &Ground) -> SiteMap {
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
    let mut water: Vec<Vec<Point>> = areas(&raw.water).into_iter().filter_map(|(_, rings)| pool(rings)).collect();
    water.sort_by(|a, b| area(b).total_cmp(&area(a)));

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
        places,
        trees,
        // Nothing is known about hills here.
        ground: map::Ground { step: HALF, cells: 2, height: vec![0.0; 4] },
        credit: CREDIT.to_owned(),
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
        let m = make(&raw(flat, 25.0), flat, &lot);
        let near = |p: Point, q: Point| (p[0] - q[0]).abs() < 0.6 && (p[1] - q[1]).abs() < 0.6;
        assert_eq!((m.buildings.len(), m.roads.len(), m.water.len()), (2, 1, 1));
        assert!(near(m.buildings[0].outline[0], [200.0, 0.0]) && area(&m.buildings[0].outline) > 0.0);
        assert!(m.buildings[0].scanned && m.buildings[0].ridge == 25.0 && m.buildings[0].eaves == 25.0);
        assert!(!m.buildings[1].scanned && m.buildings[1].eaves < m.buildings[1].ridge);
        assert!(near(m.roads[0].line[1], [500.0, 0.0]));
        // The maps on screen name nobody, so the page in the menus has to.
        assert_eq!(crate::sources::missing(&m.credit), [""; 0]);
        // The island is not water.
        assert!(inside([310.0, 310.0], &m.water[0]) && !inside([350.0, 350.0], &m.water[0]));
        // Trees stand in the wood and nowhere else, and always in the same places.
        assert!(m.trees.len() > 1000);
        assert!(m.trees.iter().all(|t| t[0] < -99.0 && t[1] > 99.0 && !(-389.0..-311.0).contains(&t[0]) | !(311.0..389.0).contains(&t[1])));
        assert_eq!(m.trees, make(&raw(flat, 25.0), flat, &lot).trees);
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
        let first = find_with(&home, &site.city, &ground, |_| Ok(raw(flat, 25.0))).unwrap();
        let plan = Plan::default().sensible(village.venture.site);
        let (layout, people) = (plan.layout(village.venture.site), holding.city(&village).data.zones.iter().map(|z| z.people).sum::<f64>());

        // A year on, the lot has another shape, a tower next door has grown, and the list is new.
        let mut other = lot();
        other.ring[2] = [40.0, 60.0];
        holding.list_lots(&village, vec![other]);
        let later = find_with(&home, &site.city, village.venture.site.lot.as_ref().unwrap(), |_| panic!("it is here already")).unwrap();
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
            let map = find_with(&home, slug, &ground, |_| Ok(raw(flat, 25.0))).unwrap();
            assert_eq!((map.drive_left, map.southern(), data.southern()), (abroad, abroad, abroad), "{slug}");
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_failed_download_leaves_nothing_behind() {
        let home = std::env::temp_dir().join(format!("life-towers-nothing-{}", std::process::id()));
        assert!(find_with(&home, &Site::deep_creek().city, &ground(), |_| Err("no web".into())).is_err());
        assert!(!home.exists());
    }
}
