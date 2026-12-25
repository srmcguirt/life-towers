//! The neighborhood as it is, and the project on it as it goes from old school to village.

use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_4, FRAC_PI_8};

use bevy::prelude::*;
use life_towers::site::layout::{self, HOME, ON_ALLEY, WALK, in_row};
use life_towers::site::lots::Ground;
use life_towers::site::map::{self, Building, Lot, Point, Road, SiteMap, inside, middle};
use life_towers::site::{Layout, Plan, Site};

use super::super::theme;
use super::cars::car;
use super::kit::{Care, Dice, Kit, Mat, Openings, Tint, at};
use super::people::{Pose, Role, person};
use super::roads::{self, Drive, Joins, is_main};
use super::terrain::{RIVER, Terrain};

/// Trees and buildings nearer than this are drawn with more care.
pub const CLOSE: f32 = 430.0;
/// Height of a shop floor, and of a floor of flats above it.
pub const GROUND: f32 = 4.8;
pub const UPPER: f32 = 3.5;

const WHITE: Tint = [0.93, 0.92, 0.89];
const DARK: Tint = [0.16, 0.17, 0.18];
pub const PANE: Tint = [0.13, 0.17, 0.20];
/// A window with somebody home.
pub const LAMP: Tint = [1.0, 0.74, 0.36];
pub const CONCRETE: Tint = [0.72, 0.71, 0.68];
const PLYWOOD: Tint = [0.70, 0.58, 0.40];
const BRICK: Tint = [0.60, 0.37, 0.30];
/// The player's own roofs stand out from the neighbors'.
const SHOP_ROOF: Tint = [0.98, 0.76, 0.30];
const HOME_ROOF: Tint = [0.92, 0.36, 0.30];
pub const COUNTRY: Tint = [0.46, 0.64, 0.32];
pub const ROAD: Tint = [0.67, 0.63, 0.65];

/// Where the trees on the plaza stand, along it. There are two rows, 6 metres from its middle.
pub const PLAZA_TREES: [f32; 5] = [-22.0, -15.0, -8.0, 8.0, 15.0];
/// Where the café tables are, from the middle of the plaza.
pub const PLAZA_TABLES: [Point; 6] = [[-21.0, -1.8], [-15.0, 2.2], [-9.0, -1.8], [9.0, 2.2], [15.0, -1.8], [21.0, 2.2]];
/// Posts with lights strung between them.
pub const PLAZA_POSTS: [Point; 7] = [[-24.0, -4.4], [-16.0, 4.4], [-8.0, -4.4], [0.0, 4.4], [8.0, -4.4], [16.0, 4.4], [24.0, -4.4]];
/// Where friends stand and talk.
pub const PLAZA_FRIENDS: [Point; 3] = [[-19.0, 7.0], [4.5, -7.2], [18.5, 3.4]];

fn halfway(w: &[Point]) -> Point {
    [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0]
}

/// Points at most eight metres apart along a piece of a road, without the last one.
fn steps(w: &[Point]) -> impl Iterator<Item = Point> + use<> {
    let (a, b) = (w[0], w[1]);
    let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 8.0).ceil().max(1.0);
    (0..n as usize).map(move |k| k as f32 / n).map(move |t| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])
}

/// The map may still have a road across a lot. It is cut in short pieces, so that only what is on the
/// lot is left out. A street that only touches the edge stays whole.
fn cut_roads(map: &mut SiteMap) {
    let edge: Vec<Point> = map.plot.iter().chain(map.plot.first()).copied().collect();
    let deep = |p: Point| inside(p, &map.plot) && layout::along(p, &edge) > 4.0;
    for r in &mut map.roads {
        let last = r.line.last().copied();
        r.line = r.line.windows(2).flat_map(|w| if steps(w).any(deep) { steps(w).collect() } else { vec![w[0]] }).chain(last).collect();
    }
}

pub struct Land {
    pub map: SiteMap,
    pub terrain: Terrain,
    pub drives: Vec<Drive>,
    pub joins: Joins,
    /// An empty lot from the city map, for which there is no aerial photo.
    lot: Option<Ground>,
}

impl Land {
    pub fn new(map: SiteMap) -> Land {
        Land::make(map, None)
    }

    fn make(mut map: SiteMap, lot: Option<Ground>) -> Land {
        if lot.is_some() {
            cut_roads(&mut map);
        }
        let terrain = Terrain::new(&map, lot.is_some());
        let mut land = Land { map, terrain, drives: Vec::new(), joins: Joins::new(), lot };
        (land.drives, land.joins) = roads::join(land.find_drives());
        land
    }

    /// An empty lot with everything around it, as it was downloaded.
    pub fn around(lot: &Ground, map: SiteMap) -> Land {
        Land::make(map, Some(lot.clone()))
    }

    /// The ground of an empty lot from the city map, level and without neighbors.
    pub fn of_lot(lot: &Ground) -> Land {
        let roads = lot.streets.iter().map(|s| Road { line: s.1.clone(), kind: "street".into(), name: Some(s.0.clone()), lanes: None }).collect();
        let ground = map::Ground { step: 400.0, cells: 2, height: vec![0.0; 4] };
        Land::around(lot, SiteMap { name: String::new(), middle: None, drive_left: false, water_level: Vec::new(), streams: Vec::new(), water_in_ground: false, half: 400.0, near: 400.0, plot: lot.ring.clone(), buildings: Vec::new(), roads, water: Vec::new(), places: Vec::new(), trees: Vec::new(), ground, credit: String::new(), release: String::new(), cover: None })
    }

    /// Height of the drawn ground, which is made of flat triangles.
    pub fn surface(&self, p: Point) -> f32 {
        self.terrain.surface(p)
    }

    /// Is this an empty lot from the city map?
    pub fn has_lot(&self) -> bool {
        self.lot.is_some()
    }

    pub fn base(&self, ring: &[Point]) -> f32 {
        ring.iter().map(|&p| self.surface(p)).fold(f32::MIN, f32::max) + 0.12
    }

    pub fn wet(&self, p: Point) -> bool {
        self.terrain.water(p).is_some()
    }

    /// A bright line around the plot, for a place that has nothing planned on it yet.
    pub fn border(&self) -> Kit {
        self.line(&self.map.plot, 1.6)
    }

    fn line(&self, plot: &[Point], wide: f32) -> Kit {
        let mut kit = Kit::default();
        let ring: Vec<Point> = plot.iter().chain(plot.first()).copied().collect();
        self.strip(&mut kit, Mat::Plain, &ring, wide, 0.35, [0.98, 0.76, 0.12]);
        kit
    }

    /// Roads that cars use, with the height of the road at every point.
    fn find_drives(&self) -> Vec<Drive> {
        let mut out = Vec::new();
        for (road, r) in self.map.roads.iter().enumerate() {
            let main = is_main(&r.kind);
            if !main && r.kind != "residential" {
                continue;
            }
            // Nobody drives across a lot.
            let pieces: Vec<&[Point]> = r.line.windows(2).collect();
            for run in pieces.split(|w| self.on_lot(w)) {
                let mut points: Vec<Point> = run.iter().flat_map(|w| steps(w)).collect();
                points.extend(run.last().map(|w| w[1]));
                points.retain(|p| p[0].abs() < self.map.half - 5.0 && p[1].abs() < self.map.half - 5.0);
                points.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.1);
                if points.len() < 2 {
                    continue;
                }
                let level: Vec<Option<f32>> = points.iter().map(|&p| self.terrain.water(p)).collect();
                let wet: Vec<bool> = level.iter().map(Option::is_some).collect();
                let raw: Vec<f32> = points.iter().zip(&level).map(|(&p, l)| l.map_or_else(|| self.surface(p) + 0.40, |l| l - RIVER + 2.6)).collect();
                // Bridges rise and fall gently.
                let smooth = |k: usize| {
                    let (a, b) = (k.saturating_sub(5), (k + 5).min(raw.len() - 1));
                    raw[a..=b].iter().sum::<f32>() / (b - a + 1) as f32
                };
                let near_water = |k: usize| wet[k.saturating_sub(5)..=(k + 5).min(wet.len() - 1)].contains(&true);
                let line: Vec<Vec3> = (0..points.len()).map(|k| at(points[k], if near_water(k) { smooth(k).max(if wet[k] { raw[k] - 0.6 } else { raw[k] }) } else { raw[k] })).collect();
                let over = line.iter().zip(&points).map(|(p, &q)| p.y - self.surface(q) >= 0.5).collect();
                out.push(Drive { road, line, over, main, ..default() });
            }
        }
        out
    }

    /// A strip along a line, following the ground.
    pub fn strip(&self, kit: &mut Kit, m: Mat, line: &[Point], wide: f32, up: f32, tint: Tint) {
        for w in line.windows(2) {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let lot = Lot { at: [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0], long: dx.hypot(dy), deep: wide, turn: dy.atan2(dx).to_degrees() };
            self.patch(kit, m, &lot, up, tint);
        }
        // Round at every corner, so that the pieces join with no notches.
        let shape = kit.of(m);
        for &p in line {
            let hub = shape.vertex(at(p, self.surface(p) + up), Vec3::Y, m.ground(), tint);
            for k in 0..=16 {
                let (s, c) = (k as f32 * FRAC_PI_8).sin_cos();
                let q = [p[0] + c * wide / 2.0, p[1] + s * wide / 2.0];
                let rim = shape.vertex(at(q, self.surface(q) + up), Vec3::Y, m.ground(), tint);
                if k > 0 {
                    shape.triangle(hub, rim - 1, rim);
                }
            }
        }
    }

    /// A surface laid over the ground.
    pub fn patch(&self, kit: &mut Kit, m: Mat, lot: &Lot, up: f32, tint: Tint) {
        let (n, k) = ((lot.long / 5.0).ceil() as usize, (lot.deep / 5.0).ceil() as usize);
        let shape = kit.of(m);
        let mut ids = Vec::new();
        for j in 0..=k {
            for i in 0..=n {
                let p = lot.point(lot.long * (i as f32 / n as f32 - 0.5), lot.deep * (j as f32 / k as f32 - 0.5));
                ids.push(shape.vertex(at(p, self.surface(p) + up), Vec3::Y, m.ground(), tint));
            }
        }
        for j in 0..k {
            for i in 0..n {
                let a = j * (n + 1) + i;
                shape.triangle(ids[a], ids[a + 1], ids[a + n + 2]);
                shape.triangle(ids[a], ids[a + n + 2], ids[a + n + 1]);
            }
        }
    }

    // ---- what is there anyway ---------------------------------------------

    /// Everything but the plot, in squares that can be left out when they are not in view.
    pub fn surroundings(&self) -> Vec<Kit> {
        let mut squares: BTreeMap<(i32, i32), Kit> = BTreeMap::new();
        let square = |p: Point| ((p[0] / 300.0).floor() as i32, (p[1] / 300.0).floor() as i32);
        for b in &self.map.buildings {
            let c = middle(&b.outline);
            if !inside(c, &self.map.plot) {
                self.neighbor(squares.entry(square(c)).or_default(), b);
            }
        }
        for (k, t) in self.map.trees.iter().enumerate() {
            let p = [t[0], t[1]];
            if self.wet(p) || inside(p, &self.map.plot) || self.lot.is_none() && inside(p, &layout::EMPTY_LOT) {
                continue;
            }
            let far = p[0].hypot(p[1]);
            let care = if far < CLOSE { Care::Near } else { Care::Far };
            squares.entry(square(p)).or_default().tree(at(p, self.surface(p)), t[2].clamp(3.0, 28.0), care, k as u32 + 1);
        }
        for d in &self.drives {
            self.bridge(squares.entry((99, 99)).or_default(), d);
        }
        let streets = squares.entry((98, 98)).or_default();
        if self.lot.is_none() {
            self.roads(streets);
        }
        self.street_life(streets);
        let mut out: Vec<Kit> = squares.into_values().collect();
        out.push(self.lot.as_ref().map_or_else(|| self.ground(), |lot| self.field(lot)));
        out
    }

    /// The ground without a photo: grass, woods and paving in their own colors, every road that is
    /// known, and the edge of the lot.
    fn field(&self, lot: &Ground) -> Kit {
        let mut kit = Kit::default();
        // Close to one shade of green, so that the map stays calm: only as different as it takes to
        // tell a wood from a field.
        let color = |p: Point| match self.map.cover.as_ref().map_or(b'.', |c| c.at(p)) {
            b'f' => [0.30, 0.50, 0.27],
            b'p' => [0.50, 0.68, 0.33],
            b'c' => [0.66, 0.68, 0.36],
            b'w' => [0.36, 0.54, 0.38],
            b's' => [0.80, 0.72, 0.54],
            b'b' => [0.60, 0.64, 0.42],
            _ => COUNTRY,
        };
        self.terrain.draw(&mut kit, |p| {
            // A little of each neighbor, so that a wood does not end in steps.
            let near = [[-4.0, -4.0], [4.0, -4.0], [4.0, 4.0], [-4.0, 4.0]].map(|d: Point| color([p[0] + d[0], p[1] + d[1]]));
            std::array::from_fn(|c| near.iter().map(|t| t[c]).sum::<f32>() / 4.0)
        });
        for r in &self.map.roads {
            // Wider roads lie on top of the ones that join them.
            let Some((stuff, wide, up, tint)) = lot_width(r) else { continue };
            for w in r.line.windows(2).filter(|w| self.shown(w)) {
                self.strip(&mut kit, stuff, w, wide, up, tint);
            }
            // Roads with traffic have real bridges.
            if !is_main(&r.kind) && r.kind != "residential" {
                self.low_bridge(&mut kit, r, stuff, wide, up, tint);
            }
        }
        // The streets on the city's list and those on the map were not drawn by the same people, so
        // the end of the driveway may be a few steps away from the road.
        let gate = lot.way_in();
        let main = |r: &&Road| !matches!(r.kind.as_str(), "service" | "footway" | "pedestrian" | "cycleway" | "path" | "sidewalk" | "steps" | "track");
        let away = |p: Point| (p[0] - gate[0]).hypot(p[1] - gate[1]);
        let road = self.map.roads.iter().filter(main).flat_map(|r| r.line.windows(2)).map(|w| nearest(gate, &[w[0], w[1]])).min_by(|a, b| away(*a).total_cmp(&away(*b)));
        if let Some(p) = road.filter(|p| (0.5..30.0).contains(&away(*p))) {
            self.strip(&mut kit, Mat::Plain, &[gate, p], layout::ROAD, 0.36, ROAD);
        }
        let ring: Vec<Point> = self.map.plot.iter().chain(self.map.plot.first()).copied().collect();
        self.strip(&mut kit, Mat::Plain, &ring, 0.5, 0.15, WHITE);
        kit
    }

    /// Carries a path or a small road over water, just high enough to keep it dry.
    fn low_bridge(&self, kit: &mut Kit, r: &Road, m: Mat, wide: f32, up: f32, tint: Tint) {
        const SLOPE: f32 = 0.12;
        let clear = if wide < 4.0 { 0.6 } else { 1.0 };
        let mut line: Vec<Point> = r.line.windows(2).flat_map(|w| {
            let (a, b) = (w[0], w[1]);
            let n = (b[0] - a[0]).hypot(b[1] - a[1]).ceil().max(1.0);
            (0..n as usize).map(move |k| k as f32 / n).map(move |t| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])
        }).collect();
        line.extend(r.line.last());
        line.dedup();
        let top: Vec<Option<f32>> = line.iter().map(|&p| self.terrain.water(p).map(|h| h + clear)).collect();
        if top.iter().all(Option::is_none) {
            return;
        }
        let ground: Vec<f32> = line.iter().map(|&p| self.surface(p) + up).collect();
        // It climbs on both sides, over points that are a metre apart.
        let far = (clear / SLOPE) as usize + 4;
        let high: Vec<f32> = (0..line.len()).map(|k| (k.saturating_sub(far)..=(k + far).min(line.len() - 1)).filter_map(|q| top[q].map(|h| h - SLOPE * k.abs_diff(q) as f32)).fold(ground[k], f32::max)).collect();
        for k in 1..line.len() {
            let (a, b) = (line[k - 1], line[k]);
            if high[k - 1] - ground[k - 1] < 0.02 && high[k] - ground[k] < 0.02 || !self.shown(&[a, b]) {
                continue;
            }
            let (p, q) = (at(a, high[k - 1] + 0.03), at(b, high[k] + 0.03));
            let side = (q - p).cross(Vec3::Y).normalize_or_zero() * wide / 2.0;
            kit.level(m, &[p + side, q + side, q - side, p - side], tint, true);
            for s in [side, -side] {
                let down = Vec3::Y * 0.4;
                let edge = [p + s - down, q + s - down, q + s, p + s];
                kit.quad(Mat::Plain, edge, CONCRETE);
                kit.quad(Mat::Plain, [edge[1], edge[0], edge[3], edge[2]], CONCRETE);
            }
        }
    }

    /// How wide a road is drawn, and how high it lies.
    pub fn drawn(&self, r: &Road) -> Option<(f32, f32)> {
        if self.lot.is_none() { self.width(r) } else { lot_width(r).map(|(_, wide, up, _)| (wide, up)) }
    }

    /// Is this piece of a road drawn on the ground? It is not at the edge of the map, nor where a
    /// bridge carries it over water, nor across a lot.
    pub fn shown(&self, w: &[Point]) -> bool {
        let edge = self.map.half - 5.0;
        let middle = halfway(w);
        let off = |p: Point| p[0].abs() > edge || p[1].abs() > edge || self.lot.is_none() && self.wet(p);
        ![w[0], w[1], middle].into_iter().any(off) && !self.on_lot(w)
    }

    /// Does this piece of a road cross a lot from the city map? The lot is empty, so the road is
    /// either old or on the wrong side of the edge.
    fn on_lot(&self, w: &[Point]) -> bool {
        self.lot.is_some() && inside(halfway(w), &self.map.plot)
    }

    /// The same on the map around the first site.
    fn width(&self, r: &Road) -> Option<(f32, f32)> {
        Some(match r.kind.as_str() {
            "trunk" | "primary" | "secondary" | "tertiary" => (13.0, 0.42),
            "residential" | "unclassified" | "living_street" | "trunk_link" | "tertiary_link" | "motorway_link" => (7.5, 0.38),
            "service" => (4.5, 0.34),
            _ => return None,
        })
    }

    /// Every road and driveway around, on the ground.
    fn roads(&self, kit: &mut Kit) {
        for r in &self.map.roads {
            let Some((wide, up)) = self.width(r) else { continue };
            // The plot has driveways of its own.
            if wide < 5.0 && r.line.iter().any(|&p| inside(p, &self.map.plot)) {
                continue;
            }
            for w in r.line.windows(2).filter(|w| self.shown(w)) {
                self.strip(kit, Mat::Plain, w, wide, up, ROAD);
            }
        }
    }

    fn ground(&self) -> Kit {
        let mut kit = Kit::default();
        // The ground is close to level, and one shade of green is calmer than many.
        self.terrain.draw(&mut kit, |_| COUNTRY);
        kit
    }
}

/// The same around a lot from the city map: what it is made of, how wide, how high, and its color.
fn lot_width(r: &Road) -> Option<(Mat, f32, f32, Tint)> {
    Some(match r.kind.as_str() {
        "street" => (Mat::Plain, layout::ROAD, 0.39, ROAD),
        "motorway" | "trunk" | "primary" => (Mat::Plain, 13.0, 0.42, ROAD),
        "secondary" | "tertiary" => (Mat::Plain, 13.0, 0.41, ROAD),
        "residential" | "unclassified" | "living_street" => (Mat::Plain, 7.5, 0.40, ROAD),
        "service" => (Mat::Plain, 4.5, 0.34, ROAD),
        "footway" | "pedestrian" | "cycleway" | "path" | "sidewalk" => (Mat::Paving, 1.8, 0.30, CONCRETE),
        _ => return None,
    })
}

// ---- the project -----------------------------------------------------------------

/// Everything that decides how the plot looks. When it changes, the plot is drawn again.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub plan: Plan,
    pub phase: Phase,
    /// Trade of the tenant in every shop, building by building.
    pub shops: Vec<Option<Tint>>,
    pub sold: u32,
    pub plaza: bool,
    /// The whole village as it will be, and twentieths of the work on what is being added to it.
    pub more: Option<(Plan, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Not the player's.
    Before,
    /// The player's, with nothing built on it yet.
    Planned,
    /// In twentieths of the building work.
    Building(u32),
    Done,
}

/// How far along one building is, from 0 to 1, when they start one after another.
fn along(p: f32, start: f32, long: f32) -> f32 {
    ((p - start) / long).clamp(0.0, 1.0)
}

impl Look {
    fn empty(&self) -> bool {
        matches!(self.phase, Phase::Before | Phase::Planned)
    }

    /// How far the building work is, from 0 to 1.
    pub fn progress(&self) -> f32 {
        match self.phase {
            Phase::Before | Phase::Planned => 0.0,
            Phase::Building(k) => k as f32 / 20.0,
            Phase::Done => 1.0,
        }
    }
}

impl Land {
    pub fn project(&self, site: &Site, look: &Look) -> Kit {
        let mut kit = Kit::default();
        let plan = look.plan;
        let p = look.progress();
        let (before, done) = (look.empty(), look.phase == Phase::Done);
        let was = plan.layout(site);
        let ground = look.more.map_or_else(|| was.clone(), |(whole, _)| whole.layout(site));
        // What was here before the builders came back, and how far they are with the rest.
        let (old_shops, old_homes) = (was.shops.len(), was.rows.len());
        let added = look.more.map_or(1.0, |m| m.1 as f32 / 20.0);
        let whole = look.more.map_or(plan, |m| m.0);
        let (shops, homes) = (&ground.shops, &ground.rows);

        let kept = |t: Point| before || (ground.free(t, 1.5) && !inside(t, &layout::ANNEX.corners()));
        for (k, t) in self.map.trees.iter().enumerate() {
            let q = [t[0], t[1]];
            if inside(q, &self.map.plot) && kept(q) {
                kit.tree(at(q, self.surface(q)), t[2].clamp(3.0, 26.0), Care::Close, k as u32 + 1);
            }
        }
        if before {
            for b in self.map.buildings.iter().filter(|b| inside(middle(&b.outline), &self.map.plot)) {
                self.old_school(&mut kit, b);
            }
            return kit;
        }

        if p >= 0.85 {
            self.lawn(&mut kit);
        }
        // Ground works first: bare earth, then paving and lawns.
        let grown = |l: &Lot, by: f32| Lot { long: l.long + by, deep: l.deep + by, ..*l };
        let soil = Mat::Earth;
        // Before there is a lawn, the bare ground shows where work goes on.
        if p < 0.85 {
            self.patch(&mut kit, soil, &Lot::new(43.0, -77.0, 88.0, 78.0, -12.8), 0.10, [1.0; 3]);
            for l in shops {
                self.patch(&mut kit, soil, &grown(l, 12.0), 0.13, [1.0; 3]);
            }
            for l in homes {
                self.patch(&mut kit, soil, &grown(l, 11.0), 0.12, [1.0; 3]);
            }
        }
        for l in shops.iter().skip(old_shops).chain(homes.iter().skip(old_homes)) {
            self.patch(&mut kit, soil, &grown(l, 9.0), 0.16, [1.0; 3]);
        }
        // Earth until the paving starts. Sidewalks lie a little lower than the roads they cross.
        let hard = p >= 0.55;
        let cover = |new: bool| if hard && (!new || added >= 0.55) { (Mat::Asphalt, [0.38, 0.38, 0.39]) } else { (Mat::Earth, [0.95; 3]) };
        for r in &ground.roads {
            let (stuff, tint) = cover(!was.roads.contains(r));
            self.strip(&mut kit, stuff, &r.line, r.wide, 0.22, tint);
        }
        for l in &ground.stalls {
            let (stuff, tint) = cover(!was.stalls.contains(l));
            self.patch(&mut kit, stuff, l, 0.20, tint);
        }
        if hard {
            for w in &ground.walks {
                self.strip(&mut kit, Mat::Paving, w, WALK, 0.17, CONCRETE);
            }
        }
        let paved = done || p > 0.8 || look.plaza;
        if paved {
            for l in shops {
                self.patch(&mut kit, Mat::Paving, &grown(l, 3.6), 0.15, [0.80, 0.77, 0.71]);
            }
            self.plaza(&mut kit, &ground.plaza, done || look.plaza);
        } else {
            self.builders(&mut kit, &ground.plaza);
        }

        for (b, lot) in shops.iter().enumerate() {
            let t = if b < old_shops { along(p, 0.08 * b as f32, 0.84) } else { 0.86 * added };
            let flats = whole.flats_over(b as u32);
            if b == 0 && plan.keep_school {
                self.school(&mut kit, p, look);
            } else {
                let floors = if flats { 2 } else { 1 };
                if t < 0.88 {
                    self.shell(&mut kit, lot, t / 0.88, &[GROUND, UPPER][..floors], 8);
                } else {
                    self.shops(&mut kit, b, lot, flats, look, true);
                }
            }
        }
        for (k, lot) in homes.iter().enumerate() {
            let t = if k < old_homes { along(p, 0.12 + 0.05 * k as f32, 0.42) } else { 0.99 * added };
            if t >= 1.0 { self.row(&mut kit, lot, k, layout::ROWS[..k].iter().map(in_row).sum(), look) } else { self.shell(&mut kit, lot, t, &[3.1, 3.1], in_row(lot) as usize) }
        }
        if p >= 0.8 {
            // No lines or cars yet where the builders are.
            self.finish_grounds(&mut kit, &Layout { stalls: was.stalls, ..ground }, look);
        } else {
            kit.small(|kit| self.crane(kit, [58.0, -48.0], 34.0, 0.7 + p * 9.0));
            let ring = &self.map.plot;
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 6.0).ceil().max(1.0) as usize;
                let q = |i: usize| [a[0] + (b[0] - a[0]) * i as f32 / n as f32, a[1] + (b[1] - a[1]) * i as f32 / n as f32];
                for i in 0..n {
                    let (c, d) = (q(i), q(i + 1));
                    let (y, z) = (self.surface(c), self.surface(d));
                    let f = [at(c, y + 0.1), at(d, z + 0.1), at(d, z + 1.9), at(c, y + 1.9)];
                    kit.quad(Mat::Plain, f, [0.24, 0.38, 0.30]);
                    kit.quad(Mat::Plain, [f[1], f[0], f[3], f[2]], [0.24, 0.38, 0.30]);
                }
            }
        }
        kit
    }

    /// Fresh grass over the whole plot, in two-metre squares.
    fn lawn(&self, kit: &mut Kit) {
        let ring = &self.map.plot;
        let shape = kit.of(Mat::Grass);
        let mut ids: BTreeMap<(i32, i32), u32> = BTreeMap::new();
        for j in -100..70 {
            for i in -60..60 {
                let q = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
                let spot = |c: (i32, i32)| [c.0 as f32 * 2.0, c.1 as f32 * 2.0];
                if !q.iter().any(|&c| inside(spot(c), ring)) {
                    continue;
                }
                let v = q.map(|c| {
                    *ids.entry(c).or_insert_with(|| {
                        // Squares that cross the edge of the plot are pulled back to it.
                        let p = if inside(spot(c), ring) { spot(c) } else { nearest(spot(c), ring) };
                        shape.vertex(at(p, self.surface(p) + 0.07), Vec3::Y, Mat::Grass.ground(), [0.95; 3])
                    })
                });
                shape.triangle(v[0], v[1], v[2]);
                shape.triangle(v[0], v[2], v[3]);
            }
        }
    }

    fn old_school(&self, kit: &mut Kit, b: &Building) {
        let ring = &b.outline;
        let foot = self.base(ring);
        kit.building(foot);
        let top = foot + b.eaves;
        let mut r = Dice(91);
        for k in 0..ring.len() {
            let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
            let n = ((q[0] - p[0]).hypot(q[1] - p[1]) / 4.2).floor() as usize;
            kit.wall(Mat::Plain, p, q, foot - 1.0, foot + 0.5, CONCRETE);
            if n == 0 {
                kit.wall(Mat::Brick, p, q, foot + 0.5, top, BRICK);
                continue;
            }
            let boards: Vec<bool> = (0..2 * n).map(|_| r.next() < 0.45).collect();
            let o = Openings { count: n, width: 2.5, sill: 1.1, head: 4.4, panes: (3, 3), frame: [0.80, 0.78, 0.72] };
            for f in 0..2 {
                let y = foot + 0.5 + 5.4 * f as f32;
                kit.windowed(Mat::Brick, p, q, y, y + 5.4, BRICK, o, |i| if boards[f * n + i] { (Mat::Plain, PLYWOOD) } else { (Mat::Glass, PANE) });
            }
            kit.wall(Mat::Brick, p, q, foot + 11.3, top, BRICK);
        }
        kit.level(Mat::Shingle, &ring.iter().map(|&p| at(p, top - 0.6)).collect::<Vec<_>>(), [0.80, 0.82, 0.88], false);
        for k in 0..ring.len() {
            let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
            kit.quad(Mat::Plain, [at(q, top - 0.6), at(p, top - 0.6), at(p, top), at(q, top)], CONCRETE);
        }
    }

    /// The main wing, restored: new windows, stone bands, and an entrance on the plaza.
    fn school(&self, kit: &mut Kit, p: f32, look: &Look) {
        let lot = layout::SCHOOL;
        let c = lot.corners();
        let foot = self.base(&c);
        kit.building(foot);
        let ready = p >= 0.8;
        let top = foot + 13.0;
        let brick = if ready { [0.64, 0.39, 0.32] } else { BRICK };
        let o = Openings { count: 0, width: 2.7, sill: 0.9, head: 4.6, panes: (3, 3), frame: WHITE };
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let n = if k % 2 == 0 { 16 } else { 4 };
            kit.wall(Mat::Plain, a, b, foot - 1.0, foot + 0.6, CONCRETE);
            for f in 0..2 {
                let y = foot + 0.6 + 5.4 * f as f32;
                let o = Openings { count: n, sill: if f == 0 { 0.25 } else { 0.9 }, ..o };
                // Two panes of glass to a shop. Empty ones are papered over.
                kit.windowed(Mat::Brick, a, b, y, y + 5.4, brick, o, |i| {
                    let bay = match k { 0 => i / 2, 2 => 7 - i / 2, _ => 0 };
                    let empty = ready && k % 2 == 0 && look.shops.get(f * 8 + bay).is_none_or(|t| t.is_none());
                    if empty { (Mat::Plain, [0.80, 0.74, 0.62]) } else if ready || p > 0.4 { (Mat::Glass, PANE) } else { (Mat::Plain, [0.07; 3]) }
                });
            }
            kit.wall(Mat::Brick, a, b, foot + 11.4, top, brick);
            kit.wall(Mat::Plain, a, b, top, top + 0.35, WHITE);
        }
        for (y, h) in [(foot + 5.85, 0.3), (foot + 11.2, 0.4)] {
            let l = Lot { long: lot.long + 0.3, deep: lot.deep + 0.3, ..lot };
            let k = l.corners();
            for i in 0..4 {
                kit.wall(Mat::Plain, k[i], k[(i + 1) % 4], y, y + h, WHITE);
            }
            kit.quad(Mat::Plain, k.map(|q| at(q, y + h)), WHITE);
        }
        kit.quad(Mat::Shingle, c.map(|q| at(q, top - 0.4)), SHOP_ROOF);
        for i in 0..4 {
            kit.quad(Mat::Plain, [at(c[(i + 1) % 4], top - 0.4), at(c[i], top - 0.4), at(c[i], top + 0.35), at(c[(i + 1) % 4], top + 0.35)], WHITE);
        }
        if ready {
            for (v, out) in [(lot.deep / 2.0, 1.0f32), (-lot.deep / 2.0, -1.0)] {
                // A porch with columns, and steps up to it.
                let porch = Lot { at: lot.point(0.0, v + 2.2 * out), long: 13.0, deep: 4.4, turn: lot.turn };
                kit.block(Mat::Plain, &porch, foot - 1.0, foot + 0.55, CONCRETE);
                kit.block(Mat::Plain, &Lot { at: lot.point(0.0, v + 5.0 * out), long: 8.0, deep: 1.4, turn: lot.turn }, foot - 1.0, foot + 0.27, CONCRETE);
                for u in [-5.6, -2.8, 2.8, 5.6] {
                    kit.block(Mat::Plain, &Lot { at: lot.point(u, v + 3.8 * out), long: 0.55, deep: 0.55, turn: lot.turn }, foot + 0.5, foot + 6.0, WHITE);
                }
                kit.block(Mat::Plain, &porch, foot + 6.0, foot + 6.8, WHITE);
                kit.gable(Mat::Metal, &Lot { at: porch.at, long: porch.deep, deep: porch.long, turn: lot.turn + 90.0 }, foot + 6.8, foot + 9.4, 0.3, [0.35, 0.40, 0.42], (Mat::Plain, WHITE));
            }
            for (x, tenant) in look.shops.iter().take(8).enumerate() {
                for s in [-1.0, 1.0] {
                    self.awning(kit, &lot, s, (x as f32 + 0.5) * lot.long / 8.0 - lot.long / 2.0, lot.long / 8.0, foot + 0.6 + 5.2, *tenant, x as u32);
                }
            }
        } else {
            kit.small(|kit| self.scaffold(kit, &lot, foot, top));
        }
    }

    fn scaffold(&self, kit: &mut Kit, lot: &Lot, foot: f32, top: f32) {
        let l = Lot { long: lot.long + 2.4, deep: lot.deep + 2.4, ..*lot };
        let c = l.corners();
        let steel = [0.62, 0.64, 0.66];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 2.6).ceil() as usize;
            for i in 0..n {
                let t = i as f32 / n as f32;
                let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                kit.bar(Mat::Metal, at(q, foot - 0.3), at(q, top + 0.8), 0.07, steel);
            }
            let mut y = foot + 2.0;
            while y < top + 0.8 {
                kit.bar(Mat::Metal, at(a, y), at(b, y), 0.07, steel);
                kit.bar(Mat::Plain, at(a, y - 0.9), at(b, y - 0.9), 0.22, PLYWOOD);
                y += 2.0;
            }
        }
    }

    /// A new building going up: foundations, then a frame, then sheathed walls.
    fn shell(&self, kit: &mut Kit, lot: &Lot, t: f32, floors: &[f32], bays: usize) {
        kit.next();
        if t <= 0.0 {
            return;
        }
        let foot = self.base(&lot.corners());
        kit.block(Mat::Plain, lot, foot - 1.0, foot + 0.12, CONCRETE);
        let all: f32 = floors.iter().sum();
        let up = foot + 0.12 + all * along(t, 0.12, 0.40);
        let timber = [0.78, 0.63, 0.42];
        let mut y = foot + 0.12;
        for h in floors {
            let to = (y + h).min(up);
            if to <= y + 0.2 {
                break;
            }
            for i in 0..=bays * 2 {
                for v in [-0.5, -0.17, 0.17, 0.5] {
                    let q = lot.point((lot.long - 0.3) * (i as f32 / (bays * 2) as f32 - 0.5), (lot.deep - 0.3) * v);
                    kit.bar(Mat::Plain, at(q, y), at(q, to), 0.2, timber);
                }
            }
            if up >= y + h {
                kit.block(Mat::Plain, &Lot { long: lot.long - 0.1, deep: lot.deep - 0.1, ..*lot }, y + h - 0.3, y + h, timber);
            }
            y += h;
        }
        let walls = along(t, 0.55, 0.3);
        if walls > 0.0 {
            let c = lot.corners();
            let o = Openings { count: bays, width: 1.8, sill: 0.8, head: 2.7, panes: (1, 1), frame: timber };
            let mut y = foot + 0.12;
            for (k, h) in floors.iter().enumerate() {
                if walls > k as f32 / floors.len() as f32 {
                    for i in 0..4 {
                        let o = Openings { count: if i % 2 == 0 { bays } else { 2 }, ..o };
                        kit.windowed(Mat::Plain, c[i], c[(i + 1) % 4], y, y + h, [0.80, 0.84, 0.80], o, |_| (Mat::Plain, [0.06; 3]));
                    }
                }
                y += h;
            }
            kit.small(|kit| self.scaffold(kit, lot, foot, foot + all));
        }
    }

    /// Something flat on a long side of a lot: on the side of `-deep` where `s` is -1. `u` runs to
    /// the right as seen from outside, from the middle.
    #[allow(clippy::too_many_arguments)]
    fn panel(&self, kit: &mut Kit, m: Mat, l: &Lot, s: f32, u: [f32; 2], y: [f32; 2], out: f32, tint: Tint) {
        let p = |u: f32, y: f32| at(l.point(-s * u, s * (l.deep / 2.0 + out)), y);
        kit.quad(m, [p(u[0], y[0]), p(u[1], y[0]), p(u[1], y[1]), p(u[0], y[1])], tint);
    }

    /// A tenant's awning and sign, over a shop window `step` wide with its middle at `u`. The shop
    /// is empty if there is no color.
    #[allow(clippy::too_many_arguments)]
    fn awning(&self, kit: &mut Kit, lot: &Lot, s: f32, u: f32, step: f32, ceiling: f32, tenant: Option<Tint>, look: u32) {
        let Some(tint) = tenant else { return };
        let v = s * lot.deep / 2.0;
        let y = ceiling - 1.35;
        let out = v + s * 1.5;
        let shade = tint.map(|c| c * 0.82);
        let pale = tint.map(|c| 0.80 + 0.17 * c);
        // Two in three have stripes.
        let parts = if look % 3 == 1 { 1 } else { 7 };
        let wide = step * 0.84;
        kit.detail(|kit| {
            for k in 0..parts {
                let tint = if k % 2 == 0 { shade } else { pale };
                let to = |k: usize| u - s * wide * (k as f32 / parts as f32 - 0.5);
                let (a, b) = (to(k), to(k + 1));
                let q = [at(lot.point(a, out), y - 0.55), at(lot.point(b, out), y - 0.55), at(lot.point(b, v), y + 0.2), at(lot.point(a, v), y + 0.2)];
                kit.quad(Mat::Plain, q, tint);
                kit.quad(Mat::Plain, [q[1], q[0], q[3], q[2]], tint.map(|c| c * 0.62));
                let drop = Vec3::Y * if k % 2 == 0 { 0.34 } else { 0.24 };
                kit.quad(Mat::Plain, [q[0] - drop, q[1] - drop, q[1], q[0]], tint);
            }
            // The sign over it, and one that hangs out for people walking by.
            kit.block(Mat::Plain, &Lot { at: lot.point(u, v + s * 0.10), long: step * 0.66, deep: 0.16, turn: lot.turn }, y + 0.36, y + 1.10, DARK);
            kit.block(Mat::Plain, &Lot { at: lot.point(u, v + s * 0.19), long: step * 0.46, deep: 0.06, turn: lot.turn }, y + 0.60, y + 0.86, tint.map(|c| 0.35 + 0.65 * c));
            let side = u + step * 0.46;
            kit.block(Mat::Plain, &Lot { at: lot.point(side, v + s * 0.62), long: 0.10, deep: 0.80, turn: lot.turn }, y + 0.10, y + 0.80, tint);
            kit.bar(Mat::Metal, at(lot.point(side, v), y + 0.90), at(lot.point(side, v + s * 1.05), y + 0.90), 0.06, DARK);
        });
    }

    /// The door of a shop, and what it has in its window. `u` is the middle of the window, `wide` its width.
    #[allow(clippy::too_many_arguments)]
    fn window(&self, kit: &mut Kit, l: &Lot, s: f32, u: f32, wide: f32, foot: f32, tenant: Option<Tint>, look: u32) {
        let mut r = Dice::of(look);
        // The color says what kind of business it is.
        let trade = theme::SECTOR_COLORS.iter().position(|&c| Some(super::tint(c)) == tenant).unwrap_or(0);
        // To the right as seen from outside.
        let u = -s * u;
        let pane = wide / 4.0;
        let door = if look % 2 == 0 { 0 } else { 3 };
        let left = |k: usize| u - wide / 2.0 + pane * k as f32;
        kit.detail(|kit| {
            let (a, b) = (left(door), left(door) + pane);
            self.panel(kit, Mat::Plain, l, s, [a - 0.06, b + 0.06], [foot, foot + 2.75], 0.04, tenant.map_or(DARK, |t| t.map(|c| c * 0.55)));
            let glass = if tenant.is_some() { (Mat::Light, LAMP.map(|c| c * 0.94)) } else { (Mat::Plain, [0.80, 0.74, 0.62]) };
            self.panel(kit, glass.0, l, s, [a + 0.12, b - 0.12], [foot + 0.35, foot + 2.30], 0.06, glass.1);
            self.panel(kit, Mat::Plain, l, s, [b - 0.26, b - 0.20], [foot + 0.95, foot + 1.35], 0.09, DARK);
            let Some(tint) = tenant else {
                // A sign for whoever wants the shop.
                self.panel(kit, Mat::Plain, l, s, [u - 0.75, u + 0.75], [foot + 1.45, foot + 2.35], 0.02, [0.98, 0.96, 0.92]);
                self.panel(kit, Mat::Plain, l, s, [u - 0.55, u + 0.55], [foot + 1.80, foot + 2.08], 0.04, [0.84, 0.24, 0.20]);
                return;
            };
            // Under the window, in the color of the shop.
            for k in 0..4 {
                if k == door {
                    continue;
                }
                let (a, b) = (left(k), left(k) + pane);
                self.panel(kit, Mat::Plain, l, s, [a + 0.08, b - 0.08], [foot + 0.08, foot + 0.38], 0.03, tint.map(|c| c * 0.60));
                let thing = |r: &mut Dice| [[0.62, 0.30, 0.22], [0.30, 0.40, 0.46], [0.70, 0.46, 0.18], [0.36, 0.44, 0.26], tint.map(|c| c * 0.7)][(r.next() * 4.99) as usize];
                // Something in this part of the window: from 0 to 1 across, and in metres up. Each
                // thing is a little in front of the one before.
                let out = std::cell::Cell::new(-0.172);
                let put = |kit: &mut Kit, u: [f32; 2], y: [f32; 2], tint: Tint| {
                    self.panel(kit, Mat::Plain, l, s, [a + pane * u[0], a + pane * u[1]], [foot + 0.45 + y[0], foot + 0.45 + y[1]], out.get(), tint);
                    out.set(out.get() + 0.0025);
                };
                const WOODEN: Tint = [0.50, 0.31, 0.18];
                const PAPER: Tint = [0.98, 0.96, 0.90];
                let plant = |kit: &mut Kit, u: f32, pot: Tint| {
                    put(kit, [u, u + 0.24], [0.0, 0.30], pot);
                    for (x, h) in [(-0.08, 0.80), (0.06, 1.15), (0.20, 0.70)] {
                        put(kit, [u + x, u + x + 0.12], [0.30, h], [0.24, 0.44, 0.24]);
                    }
                };
                match (trade, (k + look as usize) % 2) {
                    // Clothes on stands, and shelves.
                    (0, 0) => {
                        let cloth = thing(&mut r);
                        put(kit, [0.48, 0.52], [0.0, 0.7], WOODEN);
                        put(kit, [0.32, 0.68], [0.55, 1.0], cloth);
                        put(kit, [0.26, 0.74], [1.0, 1.45], cloth.map(|c| c * 0.85));
                        put(kit, [0.43, 0.57], [1.50, 1.75], WOODEN);
                    }
                    (0 | 4, _) => for shelf in [0.45, 1.05, 1.65] {
                        put(kit, [0.06, 0.94], [shelf - 0.06, shelf], WOODEN);
                        for i in 0..if trade == 4 { 2 } else { 4 } {
                            let wide = if trade == 4 { 0.42 } else { 0.21 };
                            let x = 0.10 + wide * i as f32;
                            put(kit, [x, x + 0.62 * wide], [shelf, shelf + 0.14 + 0.24 * r.next()], if trade == 4 { [0.70, 0.52, 0.32] } else { thing(&mut r) });
                        }
                    },
                    // A counter with lamps over it.
                    (3, side) => {
                        put(kit, [0.0, 1.0], [0.0, 0.62], WOODEN);
                        put(kit, [0.47, 0.53], [1.75, 2.8], WOODEN);
                        put(kit, [0.30, 0.70], [1.50, 1.78], tint.map(|c| c * 0.6));
                        if side == 0 {
                            put(kit, [0.18, 0.40], [0.62, 0.92], [0.72, 0.74, 0.76]);
                        } else {
                            put(kit, [0.55, 0.80], [0.62, 0.76], PAPER);
                        }
                    }
                    // A cross on the glass.
                    (5, 0) => {
                        put(kit, [0.42, 0.58], [0.85, 1.75], tint);
                        put(kit, [0.24, 0.76], [1.16, 1.44], tint);
                    }
                    // Homes for sale.
                    (7, _) => for y in [0.35, 0.95, 1.55] {
                        for x in [0.12, 0.54] {
                            put(kit, [x, x + 0.34], [y, y + 0.48], PAPER);
                            put(kit, [x + 0.05, x + 0.29], [y + 0.18, y + 0.42], thing(&mut r));
                        }
                    },
                    // A desk with a screen, or a plant.
                    (1 | 2 | 6, 0) => {
                        put(kit, [0.0, 1.0], [0.0, 0.50], WOODEN);
                        put(kit, [0.44, 0.56], [0.50, 0.66], DARK);
                        put(kit, [0.22, 0.78], [0.66, 1.16], DARK);
                        put(kit, [0.26, 0.74], [0.71, 1.11], [0.44, 0.66, 0.86]);
                    }
                    _ => plant(kit, 0.36, thing(&mut r)),
                }
            }
        });
    }

    /// Shops with flats above, made to look like buildings of different ages side by side.
    fn shops(&self, kit: &mut Kit, building: usize, lot: &Lot, flats: bool, look: &Look, hall: bool) {
        let foot = self.base(&lot.corners());
        kit.building(foot);
        let looks: [(Mat, Tint, f32); 6] = [
            (Mat::Brick, [0.66, 0.41, 0.33], 1.3),
            (Mat::Boards, [0.94, 0.93, 0.89], 0.7),
            (Mat::Brick, [0.86, 0.78, 0.66], 1.7),
            (Mat::Boards, [0.40, 0.47, 0.50], 1.0),
            (Mat::Brick, [0.95, 0.93, 0.90], 0.9),
            (Mat::Brick, [0.55, 0.33, 0.28], 1.5),
        ];
        let first = [0, 8, 16][building] + if look.plan.keep_school { 8 } else { 0 };
        let tenants: Vec<Option<Tint>> = (0..8).map(|x| look.shops.get(first + x).copied().flatten()).collect();
        let part = lot.long / 4.0;
        let roof = foot + GROUND + if flats { UPPER } else { 0.0 };
        for k in 0..4 {
            let (stuff, tint, brow) = looks[(k + building * 2) % 6];
            let trim = if tint[0] > 0.8 { DARK } else { WHITE };
            // Every other front stands a little forward.
            let l = Lot { at: lot.point((k as f32 + 0.5) * part - lot.long / 2.0, 0.0), long: part, deep: lot.deep - 0.7 * (k % 2) as f32, turn: lot.turn };
            let c = l.corners();
            let shop = part / 2.0 - 1.1;
            for i in 0..4 {
                let (a, b) = (c[i], c[(i + 1) % 4]);
                kit.wall(Mat::Plain, a, b, foot - 1.0, foot, CONCRETE);
                let upstairs = |kit: &mut Kit, count: usize, width: f32| {
                    let o = Openings { count, width, sill: 0.35, head: 2.65, panes: (2, 2), frame: trim };
                    kit.windowed(stuff, a, b, foot + GROUND, roof, tint, o, |w| if (w * 5 + k * 3 + i + building) % 7 < 3 { (Mat::Light, LAMP) } else { (Mat::Glass, PANE) });
                };
                if i % 2 == 0 {
                    let o = Openings { count: 2, width: shop, sill: 0.45, head: 3.25, panes: (4, 1), frame: DARK };
                    kit.windowed(stuff, a, b, foot, foot + GROUND, tint, o, |w| {
                        let bay = 2 * k + if i == 0 { w } else { 1 - w };
                        if tenants[bay].is_some() { (Mat::Light, LAMP) } else { (Mat::Plain, [0.80, 0.74, 0.62]) }
                    });
                    if flats {
                        upstairs(kit, 4, 1.5);
                    }
                } else {
                    // One end of the second building has a painting instead of windows.
                    let end = (k == 0 && i == 3 && building != 1) || (k == 3 && i == 1);
                    kit.wall(stuff, a, b, foot, if flats && end { foot + GROUND } else { roof }, tint);
                    if flats && end {
                        upstairs(kit, 4, 1.3);
                    }
                }
                kit.wall(stuff, a, b, roof, roof + brow, tint);
                kit.quad(Mat::Plain, [at(b, roof), at(a, roof), at(a, roof + brow), at(b, roof + brow)], CONCRETE);
            }
            for s in [-1.0f32, 1.0] {
                let face = |u: f32, out: f32, long: f32, deep: f32| Lot { at: l.point(u, s * (l.deep / 2.0 + out)), long, deep, turn: l.turn };
                kit.block(Mat::Plain, &face(0.0, 0.0, part + 0.1, 0.55), roof + brow, roof + brow + 0.22, trim);
                for h in [0, 1] {
                    let u = (h as f32 - 0.5) * part / 2.0;
                    let (bay, look) = (2 * k + h, (first + 2 * k + h) as u32);
                    self.window(kit, &l, s, u, shop, foot, tenants[bay], look);
                    self.awning(kit, &l, s, u, part / 2.0, foot + GROUND, tenants[bay], look);
                    if flats {
                        kit.small(|kit| self.balcony(kit, &l, u, s, foot + GROUND + 0.1));
                    }
                }
                kit.detail(|kit| {
                    if stuff == Mat::Brick {
                        // A row of brackets under the edge, and pillars at the ends.
                        kit.block(Mat::Plain, &face(0.0, 0.06, part - 0.1, 0.14), roof + brow - 0.62, roof + brow - 0.46, trim);
                        let n = (part / 0.9) as usize;
                        for j in 0..=n {
                            kit.block(Mat::Plain, &face((part - 0.5) * (j as f32 / n as f32 - 0.5), 0.10, 0.22, 0.22), roof + brow - 0.46, roof + brow, trim);
                        }
                        for e in [-0.5, 0.5] {
                            kit.block(stuff, &face(e * (part - 0.42), 0.05, 0.42, 0.14), foot, roof + brow - 0.62, tint.map(|c| c * 0.90));
                        }
                    }
                    if flats {
                        // Stone over the windows of brick fronts, and shutters beside the others.
                        let shutter = [[0.20, 0.38, 0.40], [0.56, 0.24, 0.22], [0.24, 0.30, 0.44]][(k + building) % 3];
                        for w in 0..4 {
                            let u = (w as f32 - 1.5) * part / 4.0;
                            let y = foot + GROUND;
                            if stuff == Mat::Brick {
                                kit.block(Mat::Plain, &face(u, 0.03, 1.86, 0.14), y + 2.65, y + 2.95, trim);
                            } else {
                                for e in [-0.97, 0.97] {
                                    kit.block(Mat::Plain, &face(u + e, 0.03, 0.38, 0.08), y + 0.35, y + 2.65, shutter);
                                }
                            }
                        }
                    }
                });
            }
            kit.quad(Mat::Shingle, c.map(|q| at(q, roof + 0.02)), SHOP_ROOF);
            self.rooftop(kit, &l, roof, (building * 4 + k) as u32);
        }
        if building == 1 {
            self.mural(kit, lot, foot + 0.9, roof - 0.3);
        }
        if building == 0 && hall {
            // The market hall has a lantern on its roof, to be seen from the highway.
            let y = roof;
            let tower = Lot { at: lot.at, long: 4.6, deep: 4.6, turn: lot.turn };
            kit.block(Mat::Boards, &tower, y, y + 3.4, WHITE);
            let c = tower.corners();
            let o = Openings { count: 2, width: 1.5, sill: 0.4, head: 2.2, panes: (2, 2), frame: WHITE };
            for i in 0..4 {
                kit.windowed(Mat::Boards, c[i], c[(i + 1) % 4], y + 3.4, y + 6.2, WHITE, o, |_| (Mat::Light, LAMP));
            }
            kit.gable(Mat::Metal, &tower, y + 6.2, y + 8.8, 0.5, HOME_ROOF, (Mat::Boards, WHITE));
            kit.small(|kit| {
                let top = at(lot.at, y + 8.7);
                kit.bar(Mat::Metal, top, top + Vec3::Y * 2.1, 0.09, DARK);
                let flag = [Vec3::Y * 2.0, Vec3::Y * 1.1, Vec3::new(1.9, 1.35, 0.5), Vec3::new(1.9, 1.75, 0.5)].map(|p| top + p);
                kit.quad(Mat::Plain, flag, SHOP_ROOF);
                kit.quad(Mat::Plain, [flag[3], flag[2], flag[1], flag[0]], SHOP_ROOF);
            });
        }
    }

    /// What stands on a flat roof: machines for the air, windows to the sky, and pipes.
    fn rooftop(&self, kit: &mut Kit, l: &Lot, y: f32, look: u32) {
        let mut r = Dice::of(look + 900);
        kit.detail(|kit| {
            let spot = |r: &mut Dice, v: f32| l.point((l.long - 5.0) * (r.next() - 0.5), v + r.next());
            let unit = Lot { at: spot(&mut r, 1.6), long: 2.6, deep: 1.7, turn: l.turn };
            kit.block(Mat::Metal, &unit, y, y + 1.25, [0.72, 0.74, 0.76]);
            for u in [-0.62, 0.62] {
                let c = unit.point(u, 0.0);
                let rim = |k: i32| at([c[0] + 0.48 * (k as f32 * FRAC_PI_4).cos(), c[1] + 0.48 * (k as f32 * FRAC_PI_4).sin()], y + 1.27);
                for k in (0..8).step_by(2) {
                    kit.quad(Mat::Plain, [at(c, y + 1.27), rim(k), rim(k + 1), rim(k + 2)], DARK);
                }
            }
            if look % 2 == 0 {
                for k in 0..2 {
                    let g = Lot { at: l.point(-l.long / 4.0 + 2.6 * k as f32, -l.deep / 4.0), long: 1.8, deep: 1.3, turn: l.turn };
                    kit.block(Mat::Plain, &g, y, y + 0.35, WHITE);
                    kit.quad(Mat::Glass, Lot { long: 1.5, deep: 1.0, ..g }.corners().map(|q| at(q, y + 0.37)), [0.20, 0.26, 0.32]);
                }
            } else {
                // The way up to the roof.
                let hut = Lot { at: l.point(l.long / 4.0, -l.deep / 4.0), long: 2.4, deep: 2.8, turn: l.turn };
                kit.block(Mat::Plain, &hut, y, y + 2.3, CONCRETE);
                self.panel(kit, Mat::Plain, &hut, -1.0, [-0.45, 0.45], [y + 0.05, y + 1.95], 0.02, [0.36, 0.42, 0.46]);
            }
            for _ in 0..2 {
                let p = spot(&mut r, -1.5);
                kit.bar(Mat::Metal, at(p, y), at(p, y + 0.8), 0.22, [0.66, 0.66, 0.68]);
            }
        });
    }

    /// A painting on the end wall: the sun going down over the water.
    fn mural(&self, kit: &mut Kit, lot: &Lot, y0: f32, y1: f32) {
        // Seen as the long side of a lot that is turned around the corner.
        let l = Lot { at: lot.at, long: lot.deep, deep: lot.long, turn: lot.turn - 90.0 };
        let (w, h) = (l.long / 2.0 - 1.0, y1 - y0);
        kit.detail(|kit| {
            const SKY: [Tint; 4] = [[0.98, 0.62, 0.36], [0.96, 0.45, 0.40], [0.82, 0.36, 0.52], [0.46, 0.30, 0.56]];
            for (k, tint) in SKY.into_iter().enumerate() {
                let y = |k: usize| y0 + h * (0.34 + 0.165 * k as f32);
                self.panel(kit, Mat::Plain, &l, -1.0, [-w, w], [y(k), y(k + 1)], 0.03, tint);
            }
            let p = |u: f32, y: f32, out: f32| at(l.point(u, -(l.deep / 2.0 + out)), y);
            // The sun, half of it over the water.
            let (big, sea) = (h * 0.42, y0 + h * 0.34);
            let rim = |k: i32| { let a = k as f32 * FRAC_PI_8 / 2.0; p(-w * 0.2 + big * a.cos(), sea + big * a.sin(), 0.05) };
            for k in (0..16).step_by(2) {
                kit.quad(Mat::Plain, [p(-w * 0.2, sea, 0.05), rim(k), rim(k + 1), rim(k + 2)], [1.0, 0.86, 0.42]);
            }
            // Two rows of waves.
            for (row, tint) in [[0.12, 0.46, 0.56], [0.10, 0.30, 0.46]].into_iter().enumerate() {
                let (top, out, n) = (sea - h * 0.17 * row as f32, 0.07 + 0.02 * row as f32, 7 + 2 * row);
                let wide = 2.0 * w / n as f32;
                self.panel(kit, Mat::Plain, &l, -1.0, [-w, w], [y0, top - 0.25], out, tint);
                for k in 0..n {
                    let u = -w + wide * k as f32;
                    kit.quad(Mat::Plain, [p(u, top - 0.25, out), p(u + wide, top - 0.25, out), p(u + wide * 0.72, top + 0.20, out), p(u + wide * 0.45, top + 0.05, out)], tint);
                }
            }
            // A heron on one leg.
            const BIRD: Tint = [0.97, 0.93, 0.88];
            let (u, y) = (w * 0.55, y0 + h * 0.20);
            let part = |kit: &mut Kit, q: [[f32; 2]; 4]| kit.quad(Mat::Plain, q.map(|[a, b]| p(u + a * h * 0.10, y + b * h * 0.10, 0.12)), BIRD);
            part(kit, [[-0.12, 0.0], [0.06, 0.0], [0.06, 2.2], [-0.12, 2.2]]);
            part(kit, [[-1.5, 1.9], [0.5, 2.1], [0.9, 3.0], [-0.2, 3.2]]);
            part(kit, [[0.5, 2.8], [0.9, 2.9], [0.65, 4.9], [0.35, 4.8]]);
            part(kit, [[0.35, 4.7], [2.0, 4.75], [0.9, 5.15], [0.4, 5.2]]);
        });
    }

    fn balcony(&self, kit: &mut Kit, l: &Lot, u: f32, s: f32, y: f32) {
        let v = l.deep / 2.0;
        let b = Lot { at: l.point(u, s * (v + 0.7)), long: 3.6, deep: 1.4, turn: l.turn };
        kit.block(Mat::Plain, &b, y, y + 0.16, CONCRETE);
        let rail = |a: f32, c: f32, h: f32| at(l.point(u + a, s * (v + c)), y + h);
        for h in [0.55, 1.1] {
            kit.bar(Mat::Metal, rail(-1.8, 1.35, h), rail(1.8, 1.35, h), 0.05, DARK);
            for e in [-1.8, 1.8] {
                kit.bar(Mat::Metal, rail(e, 0.0, h), rail(e, 1.35, h), 0.05, DARK);
            }
        }
        for k in 0..=12 {
            let a = -1.8 + 0.3 * k as f32;
            kit.bar(Mat::Metal, rail(a, 1.35, 0.1), rail(a, 1.35, 1.1), 0.03, DARK);
        }
    }

    /// Homes in a row, with `before` of them in the rows that were built earlier. Their front doors
    /// are on the side of `-deep`.
    fn row(&self, kit: &mut Kit, lot: &Lot, index: usize, before: u32, look: &Look) {
        let foot = self.base(&lot.corners()) + 0.25;
        kit.building(foot);
        let n = in_row(lot) as usize;
        let before = before as usize;
        let w = HOME;
        let (floor, eaves) = (3.0, foot + 6.1);
        let walls: [(Mat, Tint); 6] =
            [(Mat::Boards, [0.94, 0.93, 0.90]), (Mat::Boards, [0.60, 0.68, 0.72]), (Mat::Brick, [0.74, 0.44, 0.35]), (Mat::Boards, [0.71, 0.74, 0.65]), (Mat::Boards, [0.86, 0.80, 0.69]), (Mat::Brick, [0.93, 0.91, 0.87])];
        let doors: [Tint; 4] = [[0.52, 0.16, 0.14], [0.14, 0.26, 0.36], [0.17, 0.30, 0.23], [0.80, 0.60, 0.22]];
        kit.gable(Mat::Shingle, lot, eaves, eaves + 3.3, 0.45, HOME_ROOF, (Mat::Boards, walls[index % 6].1));
        for h in 0..n {
            kit.building(foot);
            let (stuff, tint) = walls[(h + index * 2) % 6];
            let l = Lot { at: lot.point((h as f32 + 0.5) * w - lot.long / 2.0, 0.0), long: w, deep: lot.deep - 0.5 * (h % 2) as f32, turn: lot.turn };
            let c = l.corners();
            for i in 0..4 {
                let (a, b) = (c[i], c[(i + 1) % 4]);
                kit.wall(Mat::Plain, a, b, foot - 1.2, foot, CONCRETE);
                let ends = (h == 0 && i == 3) || (h == n - 1 && i == 1);
                if i % 2 == 0 || ends {
                    let o = Openings { count: 2, width: 1.15, sill: 0.8, head: 2.45, panes: (2, 2), frame: WHITE };
                    for f in 0..2 {
                        let y = foot + floor * f as f32;
                        kit.windowed(stuff, a, b, y, if f == 0 { y + floor } else { eaves + 0.05 }, tint, o, |w| if ((before + h) as u32) < look.sold && (w * 3 + f * 2 + h * 5 + i) % 5 < 2 { (Mat::Light, LAMP) } else { (Mat::Glass, PANE) });
                    }
                }
            }
            // Porch and front door.
            let (u, v) = (-w / 4.0, -l.deep / 2.0);
            kit.block(Mat::Plain, &Lot { at: l.point(u, v - 0.04), long: 1.7, deep: 0.12, turn: l.turn }, foot, foot + 2.6, WHITE);
            kit.block(Mat::Plain, &Lot { at: l.point(u, v - 0.10), long: 1.05, deep: 0.10, turn: l.turn }, foot, foot + 2.2, doors[(h + index) % 4]);
            kit.block(Mat::Plain, &Lot { at: l.point(u, v - 0.95), long: 2.9, deep: 1.9, turn: l.turn }, foot - 1.0, foot - 0.04, CONCRETE);
            for e in [-1.3, 1.3] {
                kit.block(Mat::Plain, &Lot { at: l.point(u + e, v - 1.75), long: 0.16, deep: 0.16, turn: l.turn }, foot - 0.1, foot + 2.7, WHITE);
            }
            kit.block(Mat::Shingle, &Lot { at: l.point(u, v - 1.0), long: 3.2, deep: 2.2, turn: l.turn }, foot + 2.7, foot + 2.9, HOME_ROOF);
            kit.block(Mat::Plain, &Lot { at: l.point(u, v - 2.15), long: 1.5, deep: 0.5, turn: l.turn }, foot - 1.0, foot - 0.18, CONCRETE);
            kit.detail(|kit| {
                let shutter = doors[(h + index) % 4].map(|c| c * 0.9);
                for s in [-1.0f32, 1.0] {
                    for (f, e) in [(0, -1.0f32), (0, 1.0), (1, -1.0), (1, 1.0)] {
                        let (y, u) = (foot + floor * f as f32, e * w / 4.0);
                        // The front door is on the left, and the garage on the right where there is no alley.
                        let taken = f == 0 && (e < 0.0 || index >= ON_ALLEY);
                        if stuff == Mat::Brick {
                            kit.block(Mat::Plain, &Lot { at: l.point(u, s * (l.deep / 2.0 + 0.03)), long: 1.5, deep: 0.12, turn: l.turn }, y + 2.45, y + 2.68, WHITE);
                        } else if s < 0.0 && !taken {
                            for side in [-0.78, 0.78] {
                                kit.block(Mat::Plain, &Lot { at: l.point(u + side, s * (l.deep / 2.0 + 0.03)), long: 0.34, deep: 0.08, turn: l.turn }, y + 0.8, y + 2.45, shutter);
                            }
                        }
                    }
                }
                // A lamp by the door.
                kit.block(Mat::Light, &Lot { at: l.point(u + 1.05, v - 0.10), long: 0.16, deep: 0.16, turn: l.turn }, foot + 1.75, foot + 2.05, LAMP);
            });
            if h % 2 == 1 {
                let stack = Lot { at: l.point(-w / 2.0, 1.3), long: 0.9, deep: 0.7, turn: l.turn };
                kit.block(Mat::Brick, &stack, eaves + 0.6, eaves + 4.1, BRICK);
                kit.block(Mat::Plain, &Lot { long: 1.1, deep: 0.9, ..stack }, eaves + 4.1, eaves + 4.25, CONCRETE);
            }
            // Every other home has a gable of its own over the front.
            if h % 2 == 0 {
                let g = Lot { at: l.point(0.0, -l.deep / 4.0), long: l.deep / 2.0 + 0.3, deep: w * 0.8, turn: l.turn - 90.0 };
                kit.gable(Mat::Shingle, &g, eaves, eaves + 2.6, 0.3, HOME_ROOF, (stuff, tint));
            }
            // The garage is on the alley, or beside the front door where there is no alley.
            let (side, along, drive) = if index < ON_ALLEY { (1.0, -w / 5.0, 5.5) } else { (-1.0, w / 5.0, 9.1) };
            let wall = l.deep / 2.0;
            let door = Lot { at: l.point(along, side * (wall + 0.05)), long: 2.7, deep: 0.12, turn: l.turn };
            kit.detail(|kit| {
                kit.block(Mat::Plain, &door, foot, foot + 2.3, WHITE);
                for k in 0..4 {
                    let y = foot + 0.08 + 0.55 * k as f32;
                    for u in [-1.25, 0.05] {
                        let (m, tint) = if k == 3 { (Mat::Glass, PANE) } else { (Mat::Plain, WHITE.map(|c| c * 0.93)) };
                        self.panel(kit, m, &door, side, [u, u + 1.2], [y, y + 0.45], 0.02, tint);
                    }
                }
            });
            let sold = ((before + h) as u32) < look.sold;
            if sold && (h + index) % 3 != 1 {
                let spot = Lot { at: l.point(along, side * (wall + 3.0)), long: 4.9, deep: 1.8, turn: l.turn + 90.0 };
                self.car(kit, &spot, (h * 7 + index * 31) as u32);
            }
            self.patch(kit, Mat::Paving, &Lot { at: l.point(along, side * (wall + drive / 2.0)), long: 2.9, deep: drive, turn: l.turn }, 0.16, CONCRETE);
            self.patch(kit, Mat::Paving, &Lot { at: l.point(u, v - 3.8), long: 1.2, deep: 3.9, turn: l.turn }, 0.18, CONCRETE);
            let shrub = l.point(if index < ON_ALLEY { w / 5.0 } else { -w * 0.46 }, v - 1.0);
            kit.tree(at(shrub, self.surface(shrub)), 1.5, Care::Close, (index * 31 + h * 7 + 3) as u32);
        }
    }

    fn plaza(&self, kit: &mut Kit, l: &Lot, lively: bool) {
        self.patch(kit, Mat::Paving, l, 0.24, [0.86, 0.78, 0.68]);
        let y = |p: Point| self.surface(p) + 0.24;
        let ring = |r: f32, k: usize| l.point(r * (k as f32 * FRAC_PI_8).cos(), r * (k as f32 * FRAC_PI_8).sin());
        // Bands of another stone, around the fountain and along the edges.
        const CLAY: Tint = [0.80, 0.56, 0.44];
        let f = y(l.at);
        for k in 0..16 {
            let band = [ring(4.7, k), ring(4.7, k + 1), ring(4.1, k + 1), ring(4.1, k)];
            kit.level(Mat::Paving, &band.map(|q| at(q, y(q) + 0.02)), CLAY, true);
        }
        for s in [-1.0, 1.0] {
            self.patch(kit, Mat::Paving, &Lot { at: l.point(0.0, s * (l.deep / 2.0 - 0.9)), long: l.long - 1.2, deep: 0.6, turn: l.turn }, 0.26, CLAY);
            self.patch(kit, Mat::Paving, &Lot { at: l.point(s * (l.long / 2.0 - 0.9), 0.0), long: 0.6, deep: l.deep - 2.4, turn: l.turn }, 0.26, CLAY);
        }
        // A round fountain in the middle, with a bowl over it.
        const BASIN: Tint = [0.20, 0.32, 0.36];
        for k in 0..16 {
            let (a, b, c, d) = (ring(3.2, k), ring(3.2, k + 1), ring(2.8, k + 1), ring(2.8, k));
            kit.wall(Mat::Plain, a, b, f, f + 0.55, CONCRETE);
            kit.quad(Mat::Plain, [at(a, f + 0.55), at(b, f + 0.55), at(c, f + 0.55), at(d, f + 0.55)], WHITE);
            kit.quad(Mat::Glass, [at(d, f + 0.42), at(c, f + 0.42), at(l.at, f + 0.42), at(l.at, f + 0.42)], BASIN);
            let (a, b, c, d) = (ring(1.25, k), ring(1.25, k + 1), ring(0.4, k + 1), ring(0.4, k));
            kit.quad(Mat::Plain, [at(d, f + 1.15), at(c, f + 1.15), at(b, f + 1.60), at(a, f + 1.60)], WHITE);
            kit.quad(Mat::Glass, [at(a, f + 1.56), at(b, f + 1.56), at(l.at, f + 1.56), at(l.at, f + 1.56)], BASIN);
        }
        kit.block(Mat::Plain, &Lot { at: l.at, long: 0.6, deep: 0.6, turn: 0.0 }, f, f + 1.3, WHITE);
        kit.block(Mat::Plain, &Lot { at: l.at, long: 0.24, deep: 0.24, turn: 0.0 }, f + 1.3, f + 2.2, WHITE);
        kit.small(|kit| {
            // Water, up from the middle and over the edge.
            for k in 0..8 {
                let arc = |t: f32| { let p = ring(2.35 * t, 2 * k); at(p, f + 2.2 + 1.5 * t - 3.2 * t * t) };
                for i in 0..5 {
                    kit.bar(Mat::Plain, arc(i as f32 / 5.0), arc((i + 1) as f32 / 5.0), 0.09, [0.84, 0.94, 1.0]);
                }
            }
        });
        for (i, u) in PLAZA_TREES.into_iter().enumerate() {
            for v in [-6.0, 6.0] {
                let p = l.point(u, v);
                kit.tree(at(p, y(p)), 6.2, Care::Close, (i * 17) as u32 + (v + 9.0) as u32);
                // A bed of flowers under it.
                kit.small(|kit| {
                    let bed = Lot { at: p, long: 1.7, deep: 1.7, turn: l.turn };
                    kit.block(Mat::Plain, &bed, y(p), y(p) + 0.34, CONCRETE);
                    for (n, tint) in [[0.90, 0.36, 0.42], [0.98, 0.80, 0.34], [0.30, 0.52, 0.26], [0.94, 0.60, 0.70]].into_iter().enumerate() {
                        let q = bed.point([-0.45, 0.45][n % 2], [-0.45, 0.45][n / 2]);
                        kit.of(Mat::Leaves).ball(at(q, y(p) + 0.42), Vec3::new(0.42, 0.26, 0.42), 4, 6, tint);
                    }
                });
                kit.detail(|kit| {
                    let seat = |u0: f32, v0: f32, long: f32, deep: f32| Lot { at: l.point(u + 2.6 + u0, v + v0), long, deep, turn: l.turn };
                    kit.block(Mat::Plain, &seat(0.0, 0.0, 1.8, 0.5), y(p) + 0.38, y(p) + 0.46, PLYWOOD);
                    let back = v.signum() * 0.24;
                    kit.block(Mat::Plain, &seat(0.0, back, 1.8, 0.07), y(p) + 0.62, y(p) + 0.88, PLYWOOD);
                    for e in [-0.7, 0.7] {
                        kit.block(Mat::Plain, &seat(e, 0.0, 0.1, 0.45), y(p), y(p) + 0.38, DARK);
                        kit.block(Mat::Plain, &seat(e, back, 0.07, 0.07), y(p) + 0.38, y(p) + 0.88, DARK);
                    }
                });
                if lively && (i * 2 + (v > 0.0) as usize) % 3 == 0 {
                    // Somebody taking a rest, with their back to the trees.
                    let who = Lot { at: l.point(u + 2.3, v - 0.10 * v.signum()), long: 1.0, deep: 1.0, turn: l.turn - 90.0 * v.signum() };
                    person(kit, &who, y(p), 60 + i as u32 * 2 + (v > 0.0) as u32, Pose::Sit, Role::Passer);
                }
            }
        }
        if !lively {
            return;
        }
        // Café tables, with somebody at most of them.
        let bright: [Tint; 4] = [[0.95, 0.24, 0.18], [0.99, 0.97, 0.90], [0.10, 0.62, 0.90], [1.0, 0.80, 0.12]];
        let mut r = Dice::of(41);
        for (k, [u, v]) in PLAZA_TABLES.into_iter().enumerate() {
            let p = l.point(u, v);
            kit.next();
            let f = y(p);
            let turn = 20.0 * k as f32;
            kit.bar(Mat::Plain, at(p, f), at(p, f + 2.5), 0.07, DARK);
            kit.block(Mat::Plain, &Lot { at: p, long: 1.0, deep: 1.0, turn }, f + 0.70, f + 0.75, WHITE);
            for i in 0..8 {
                let q = |i: i32| [p[0] + 1.6 * (i as f32 * FRAC_PI_4).cos(), p[1] + 1.6 * (i as f32 * FRAC_PI_4).sin()];
                let (a, b, top) = (at(q(i), f + 2.2), at(q(i + 1), f + 2.2), at(p, f + 2.75));
                let tint = if i % 2 == 0 { bright[k % 4] } else { bright[k % 4].map(|c| 0.70 + 0.28 * c) };
                kit.quad(Mat::Plain, [a, b, top, top], tint);
                kit.quad(Mat::Plain, [b, a, top, top], tint.map(|c| c * 0.6));
                let drop = Vec3::Y * 0.16;
                kit.quad(Mat::Plain, [a - drop, b - drop, b, a], tint);
            }
            for i in 0..3 {
                let way = Lot { at: p, long: 0.0, deep: 0.0, turn: turn + 120.0 * i as f32 };
                let chair = Lot { at: way.point(0.98, 0.0), long: 0.42, deep: 0.42, turn: way.turn + 180.0 };
                kit.detail(|kit| {
                    kit.block(Mat::Plain, &chair, f + 0.40, f + 0.45, bright[(k + 1) % 4]);
                    kit.block(Mat::Plain, &Lot { at: chair.point(-0.20, 0.0), long: 0.05, ..chair }, f + 0.45, f + 0.86, bright[(k + 1) % 4]);
                    for (a, b) in [(-0.17, -0.17), (-0.17, 0.17), (0.17, -0.17), (0.17, 0.17)] {
                        kit.block(Mat::Plain, &Lot { at: chair.point(a, b), long: 0.05, deep: 0.05, ..chair }, f, f + 0.40, DARK);
                    }
                });
                if r.next() < 0.62 {
                    person(kit, &chair, f, (k * 3 + i) as u32 + 100, Pose::Sit, Role::Passer);
                }
            }
        }
        // Friends who ran into each other.
        for (k, [u, v]) in PLAZA_FRIENDS.into_iter().enumerate() {
            for s in [0.0, 180.0] {
                let who = Lot { at: l.point(u, v), long: 0.0, deep: 0.0, turn: l.turn + 35.0 * k as f32 + s };
                person(kit, &Lot { at: who.point(-0.55, 0.0), long: 1.0, deep: 1.0, ..who }, y(who.at), 140 + 2 * k as u32 + (s > 0.0) as u32, Pose::Stand, Role::Passer);
            }
        }
        // Lights strung back and forth between posts.
        kit.small(|kit| {
            let post = |k: usize| l.point(PLAZA_POSTS[k][0], PLAZA_POSTS[k][1]);
            for k in 0..PLAZA_POSTS.len() {
                let p = post(k);
                let top = at(p, y(p) + 4.4);
                kit.bar(Mat::Plain, at(p, y(p)), top, 0.10, DARK);
                if k + 1 == PLAZA_POSTS.len() {
                    break;
                }
                let next = at(post(k + 1), y(post(k + 1)) + 4.4);
                let hang = |t: f32| top.lerp(next, t) - Vec3::Y * 3.4 * t * (1.0 - t);
                for i in 0..10 {
                    let (a, b) = (hang(i as f32 / 10.0), hang((i + 1) as f32 / 10.0));
                    kit.bar(Mat::Plain, a, b, 0.03, DARK);
                    if i > 0 {
                        kit.of(Mat::Light).ball(a - Vec3::Y * 0.12, Vec3::splat(0.12), 3, 5, [1.0, 0.86, 0.50]);
                    }
                }
            }
        });
    }

    /// What builders leave around: a digger, an office in a box, and piles of what they need.
    fn builders(&self, kit: &mut Kit, l: &Lot) {
        let y = self.surface(l.at) + 0.1;
        const YELLOW: Tint = [0.96, 0.72, 0.16];
        let part = |u: f32, v: f32, long: f32, deep: f32| Lot { at: l.point(u, v), long, deep, turn: l.turn };
        kit.next();
        kit.detail(|kit| {
            // The digger.
            for v in [-1.05, 1.05] {
                kit.block(Mat::Plain, &part(0.0, v, 3.6, 0.55), y, y + 0.8, DARK);
            }
            kit.block(Mat::Plain, &part(-0.5, 0.0, 3.0, 2.3), y + 0.95, y + 1.9, YELLOW);
            kit.block(Mat::Plain, &part(0.3, 0.55, 1.4, 1.1), y + 1.9, y + 2.9, YELLOW);
            kit.block(Mat::Glass, &part(0.35, 0.56, 1.42, 0.95), y + 2.0, y + 2.75, PANE);
            let [a, b, c] = [(1.0, 1.7), (3.4, 3.9), (5.4, 1.6)].map(|(u, h)| at(l.point(u, -0.35), y + h));
            kit.bar(Mat::Plain, a, b, 0.42, YELLOW);
            kit.bar(Mat::Plain, b, c, 0.32, YELLOW);
            kit.block(Mat::Plain, &part(5.2, -0.35, 0.8, 0.95), y + 0.85, y + 1.6, DARK);
        });
        kit.next();
        let office = part(-9.0, 5.0, 6.0, 2.5);
        kit.block(Mat::Plain, &office, y, y + 2.6, [0.90, 0.88, 0.82]);
        kit.detail(|kit| {
            self.panel(kit, Mat::Plain, &office, -1.0, [-2.4, -1.5], [y + 0.1, y + 2.1], 0.02, [0.24, 0.42, 0.52]);
            self.panel(kit, Mat::Glass, &office, -1.0, [-0.6, 1.8], [y + 1.0, y + 1.9], 0.02, PANE);
        });
        for (k, tint) in [[0.12, 0.52, 0.58], [0.12, 0.52, 0.58]].into_iter().enumerate() {
            kit.next();
            let hut = part(-4.0 + 1.5 * k as f32, 5.2, 1.2, 1.2);
            kit.block(Mat::Plain, &hut, y, y + 2.2, tint);
            kit.block(Mat::Plain, &Lot { long: 1.3, deep: 1.3, ..hut }, y + 2.2, y + 2.35, WHITE);
        }
        kit.detail(|kit| {
            // Boards, in piles, and a heap of sand.
            for (u, v, turn) in [(9.5, 4.0, 8.0), (10.0, 0.5, -4.0), (-8.0, -4.5, 90.0)] {
                for h in 0..3 {
                    let pile = Lot { turn: l.turn + turn, ..part(u, v, 4.2 - 0.3 * h as f32, 1.3) };
                    kit.block(Mat::Plain, &pile, y + 0.10 + 0.38 * h as f32, y + 0.42 + 0.38 * h as f32, [0.82 - 0.04 * h as f32, 0.64, 0.40]);
                }
            }
        });
        let heap = l.point(3.0, -7.0);
        kit.of(Mat::Earth).ball(at(heap, y - 0.3), Vec3::new(3.0, 1.9, 2.4), 6, 10, [1.0, 0.92, 0.74]);
    }

    /// Lines and cars on the parking spaces, and crossings, on the plot inside `ring`.
    fn marks(&self, kit: &mut Kit, ground: &Layout, look: &Look, ring: &[Point]) {
        let busy = look.shops.iter().filter(|s| s.is_some()).count() as f32 / look.shops.len().max(1) as f32;
        let mut r = Dice(5);
        for (k, l) in ground.stalls.iter().enumerate() {
            for side in [-0.5, 0.5] {
                self.patch(kit, Mat::Plain, &Lot { at: l.point(side * l.long, 0.0), long: 0.12, ..*l }, 0.24, WHITE);
            }
            if r.next() < 0.75 * busy {
                // Some back in.
                let turn = l.turn + if r.next() < 0.2 { -90.0 } else { 90.0 };
                self.car(kit, &Lot { long: 5.3, deep: 1.8, turn, ..*l }, k as u32 + 7);
            }
        }
        // White stripes wherever a sidewalk crosses a road.
        for w in ground.walks.iter().flat_map(|w| w.windows(2)) {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let line = Lot { at: w[0], long: 0.6, deep: 2.6, turn: dy.atan2(dx).to_degrees() };
            for k in 0..(dx.hypot(dy) / 1.2) as usize {
                let p = line.point(0.6 + 1.2 * k as f32, 0.0);
                if ground.to_road(p) < -0.4 && inside(p, ring) {
                    self.patch(kit, Mat::Plain, &Lot { at: p, ..line }, 0.25, WHITE);
                }
            }
        }
    }

    /// The lot between the school and the 7-Eleven, with the player's shops on it if there are any.
    pub fn corner(&self, site: &Site, look: &Look) -> Kit {
        // Nothing else shows which grass is the player's.
        let mut kit = if look.phase == Phase::Planned { self.line(&layout::EMPTY_LOT, 0.8) } else { Kit::default() };
        let ground = look.plan.layout(site);
        let (p, before) = (look.progress(), look.empty());
        for (k, t) in self.map.trees.iter().enumerate() {
            let q = [t[0], t[1]];
            if inside(q, &layout::EMPTY_LOT) && (before || ground.free(q, 1.5)) {
                kit.tree(at(q, self.surface(q)), t[2].clamp(3.0, 26.0), Care::Close, k as u32 + 1);
            }
        }
        if before {
            return kit;
        }
        let hard = p >= 0.55;
        let (stuff, tint) = if hard { (Mat::Asphalt, [0.38, 0.38, 0.39]) } else { (Mat::Earth, [0.95; 3]) };
        for r in &ground.roads {
            self.strip(&mut kit, stuff, &r.line, r.wide, 0.22, tint);
        }
        for l in &ground.stalls {
            self.patch(&mut kit, stuff, l, 0.20, tint);
        }
        if hard {
            for w in &ground.walks {
                self.strip(&mut kit, Mat::Paving, w, WALK, 0.17, CONCRETE);
            }
            self.patch(&mut kit, Mat::Paving, &ground.plaza, 0.20, [0.86, 0.78, 0.68]);
        }
        let lot = &ground.shops[0];
        if p < 0.88 {
            self.shell(&mut kit, lot, p / 0.88, &[GROUND], 8);
        } else {
            // Not the market hall: that one has a lantern on its roof.
            let tenants = Look { shops: [vec![None; 8], look.shops.clone()].concat(), plan: Plan { keep_school: false, ..look.plan }, ..look.clone() };
            self.shops(&mut kit, 1, lot, false, &tenants, false);
        }
        if look.phase == Phase::Done {
            self.marks(&mut kit, &ground, look, &layout::EMPTY_LOT);
            for u in [-3.5, 3.5] {
                let q = ground.plaza.point(u, 2.5);
                kit.tree(at(q, self.surface(q) + 0.2), 5.5, Care::Close, 7 + u as i32 as u32 % 5);
            }
        }
        kit
    }

    /// A lot from the city map, with the player's shops or homes on it if there are any.
    pub fn lot(&self, site: &Site, look: &Look) -> Kit {
        if look.empty() {
            return self.line(&self.map.plot, 0.8);
        }
        let mut kit = Kit::default();
        let (was, p) = (look.plan.layout(site), look.progress());
        let ground = look.more.map_or_else(|| was.clone(), |(whole, _)| whole.layout(site));
        let added = look.more.map_or(1.0, |m| m.1 as f32 / 20.0);
        let cover = |new: bool| if p >= 0.55 && (!new || added >= 0.55) { (Mat::Asphalt, [0.38, 0.38, 0.39]) } else { (Mat::Earth, [0.95; 3]) };
        for r in &ground.roads {
            let (stuff, tint) = cover(!was.roads.contains(r));
            self.strip(&mut kit, stuff, &r.line, r.wide, 0.22, tint);
        }
        for l in &ground.stalls {
            let (stuff, tint) = cover(!was.stalls.contains(l));
            self.patch(&mut kit, stuff, l, 0.20, tint);
        }
        if p >= 0.55 {
            for w in &ground.walks {
                self.strip(&mut kit, Mat::Paving, w, WALK, 0.17, CONCRETE);
            }
            if ground.plaza.long > 1.0 {
                self.patch(&mut kit, Mat::Paving, &ground.plaza, 0.20, [0.86, 0.78, 0.68]);
            }
        }
        for (b, l) in ground.shops.iter().enumerate() {
            let t = if b < was.shops.len() { p } else { 0.86 * added };
            if t < 0.88 { self.shell(&mut kit, l, t / 0.88, &[GROUND], 8) } else { self.shops(&mut kit, b, l, false, look, false) }
        }
        if p >= 0.85 {
            // The land around a lot is level.
            kit.level(Mat::Grass, &self.map.plot.iter().map(|&q| at(q, self.surface(q) + 0.07)).collect::<Vec<_>>(), [0.95; 3], true);
        }
        let mut before = 0;
        for (k, l) in ground.rows.iter().enumerate() {
            let t = if k < was.rows.len() { along(p, 0.05 * (k % 6) as f32, 0.65) } else { 0.99 * added };
            // The garages are beside the front doors, as there is no alley behind.
            if t >= 1.0 { self.row(&mut kit, l, k + ON_ALLEY, before, look) } else { self.shell(&mut kit, l, t, &[3.1, 3.1], in_row(l) as usize) }
            before += in_row(l);
        }
        if look.phase == Phase::Done {
            self.marks(&mut kit, &was, look, &self.map.plot);
            // Trees along the edge, where there is room.
            let ring = &self.map.plot;
            let mut r = Dice(77);
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let long = (b[0] - a[0]).hypot(b[1] - a[1]);
                let edge = Lot { at: a, long: 0.0, deep: 0.0, turn: (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees() };
                for i in 0..(long / 11.0) as usize {
                    let on = |side: f32| edge.point(11.0 * (i as f32 + 0.5), side);
                    if let Some(q) = [on(2.2), on(-2.2)].into_iter().find(|&q| inside(q, ring)).filter(|&q| ground.free(q, 1.0)) {
                        kit.tree(at(q, self.surface(q)), 5.0 + 3.5 * r.next(), Care::Close, (k * 37 + i * 11 + 5) as u32);
                    }
                }
            }
        }
        kit
    }

    fn finish_grounds(&self, kit: &mut Kit, ground: &Layout, look: &Look) {
        self.marks(kit, ground, look, &self.map.plot);
        let mut r = Dice(5);
        self.terrain.pond(kit, &layout::POND, 0.25);
        // Street trees, and lamps between them.
        for (s, road) in ground.roads.iter().enumerate().filter(|(_, r)| r.street) {
            for w in road.line.windows(2) {
                let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                let d = [(w[1][0] - w[0][0]) / len, (w[1][1] - w[0][1]) / len];
                for k in 0..(len / 7.0) as usize {
                    for side in [-7.4, 7.4f32] {
                        let along = 7.0 * (k as f32 + 0.5);
                        let p = [w[0][0] + d[0] * along - d[1] * side, w[0][1] + d[1] * along + d[0] * side];
                        if !ground.free(p, 0.7) || !inside(p, &self.map.plot) {
                            continue;
                        }
                        if k % 2 == 0 {
                            kit.tree(at(p, self.surface(p)), 5.5 + 2.0 * r.next(), Care::Close, (k * 13 + s * 101) as u32 + side as i32 as u32 % 97);
                        } else if side > 0.0 {
                            kit.small(|kit| self.lamp(kit, p));
                        }
                    }
                }
            }
        }
        for p in [[-40.0, -40.0], [-60.0, -40.0], [-46.0, -60.0], [-70.0, -80.0], [-66.0, -105.0], [-52.0, -92.0], [-84.0, 112.0], [-38.0, 128.0], [45.0, 40.0], [52.0, 25.0]] {
            if ground.free(p, 2.0) {
                kit.tree(at(p, self.surface(p)), 8.5, Care::Close, (p[0] * -3.0 - p[1]).abs() as u32);
            }
        }
    }

    fn lamp(&self, kit: &mut Kit, p: Point) {
        let y = self.surface(p);
        let part = |kit: &mut Kit, m: Mat, wide: f32, up: [f32; 2], tint: Tint| kit.block(m, &Lot { at: p, long: wide, deep: wide, turn: 0.0 }, y + up[0], y + up[1], tint);
        part(kit, Mat::Plain, 0.34, [0.0, 0.55], DARK);
        part(kit, Mat::Plain, 0.13, [0.55, 3.9], DARK);
        part(kit, Mat::Plain, 0.34, [3.9, 4.0], DARK);
        part(kit, Mat::Light, 0.36, [4.0, 4.6], LAMP);
        part(kit, Mat::Plain, 0.56, [4.6, 4.7], DARK);
        part(kit, Mat::Plain, 0.26, [4.7, 4.9], DARK);
    }

    fn crane(&self, kit: &mut Kit, p: Point, high: f32, turn: f32) {
        let y = self.surface(p);
        let yellow = [0.93, 0.72, 0.18];
        let truss = |kit: &mut Kit, a: Vec3, b: Vec3, w: f32| {
            let d = (b - a).normalize();
            let side = d.cross(if d.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }).normalize() * w / 2.0;
            let up = side.cross(d);
            let corners = [side + up, side - up, -side - up, -side + up];
            let n = ((b - a).length() / 1.8).ceil() as usize;
            for k in 0..4 {
                let (c, e) = (corners[k], corners[(k + 1) % 4]);
                kit.bar(Mat::Plain, a + c, b + c, 0.14, yellow);
                for i in 0..n {
                    let (s, t) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
                    kit.bar(Mat::Plain, a.lerp(b, s) + c, a.lerp(b, t) + e, 0.08, yellow);
                }
            }
        };
        let top = at(p, y + high);
        truss(kit, at(p, y), top + Vec3::Y * 5.0, 1.6);
        let d = Vec3::new(turn.cos(), 0.0, turn.sin());
        truss(kit, top - d * 11.0, top + d * 42.0, 1.2);
        for r in [-10.0, 38.0] {
            kit.bar(Mat::Metal, top + Vec3::Y * 5.0, top + d * r, 0.07, DARK);
        }
        let end = top - d * 10.0;
        kit.block(Mat::Plain, &Lot { at: [end.x, -end.z], long: 3.0, deep: 2.0, turn: -turn.to_degrees() }, end.y - 2.6, end.y - 0.4, CONCRETE);
        let hook = top + d * 27.0;
        kit.bar(Mat::Metal, hook, hook - Vec3::Y * (high * 0.45), 0.06, DARK);
    }

    fn car(&self, kit: &mut Kit, l: &Lot, seed: u32) {
        car(kit, l, self.surface(l.at) + 0.22, seed);
    }
}

/// The closest point on an outline.
pub fn nearest(p: Point, ring: &[Point]) -> Point {
    let on = |k: usize| {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
        [a[0] + t * dx, a[1] + t * dy]
    };
    let far = |q: &Point| (q[0] - p[0]).hypot(q[1] - p[1]);
    (0..ring.len()).map(on).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use life_towers::city::LotUse;
    use life_towers::site::map::area;

    fn land() -> Land {
        Land::new(SiteMap::load(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sites/deep-creek").as_ref()).unwrap())
    }

    /// Every state of every plan can be drawn, and the finished village is more than a lawn.
    #[test]
    fn the_corner_lot_can_be_drawn_at_every_stage() {
        let (land, site) = (land(), Site::corner_lot());
        for phase in [Phase::Before, Phase::Planned, Phase::Building(3), Phase::Building(12), Phase::Building(19), Phase::Done] {
            let look = Look { plan: Plan::default().sensible(site), phase, shops: vec![Some([0.5; 3]); 8], sold: 0, plaza: false, more: None };
            let kit = land.corner(site, &look);
            assert!(phase != Phase::Planned || kit.shapes.contains_key(&Mat::Plain), "the player can see which land is theirs");
            assert!(kit.shapes.into_values().all(|s| s.mesh().count_vertices() > 0));
        }
    }

    /// The camera goes up and down with the hills around a lot, and never into one.
    #[test]
    fn the_camera_stays_above_the_hills() {
        let lot = super::super::tests::made_up(life_towers::city::LotUse::Homes).lot.clone().unwrap();
        let mut map = Land::of_lot(&lot).map.clone();
        map.ground = map::Ground { step: 10.0, cells: 80, height: (0..6400).map(|k| 40.0 * ((k % 80) as f32 / 9.0).sin()).collect() };
        let land = Land::around(&lot, map);
        for k in 0..70 {
            let mut eye = super::super::Eye { focus: Vec3::new(k as f32 * 10.0 - 350.0, 2.0, 200.0), turn: k as f32 * 31.0, tilt: 8.0 + k as f32 / 2.0, far: 18.0 + 2.0 * k as f32 };
            eye.stand_on(&land);
            for p in [eye.focus, eye.transform().translation] {
                assert!(p.y > land.surface([p.x, -p.z]) + 1.9, "{k} {p:?}");
            }
            assert!(eye.focus.y < 85.0);
        }
    }

    /// Paths and small roads around a lot cross a river with dry feet.
    #[test]
    fn paths_do_not_run_under_water() {
        let lot = super::super::tests::made_up(life_towers::city::LotUse::Homes).lot.clone().unwrap();
        for kind in ["path", "service", "unclassified"] {
            let mut map = Land::of_lot(&lot).map.clone();
            map.ground = map::Ground { step: 10.0, cells: 80, height: vec![0.0; 6400] };
            map.water_in_ground = true;
            map.water = vec![vec![[-300.0, 200.0], [300.0, 200.0], [300.0, 230.0], [-300.0, 230.0]]];
            map.roads = vec![Road { line: vec![[200.0, 150.0], [201.0, 212.0], [205.0, 213.0], [200.0, 300.0]], kind: kind.into(), name: None, lanes: None }];
            let land = Land::around(&lot, map);
            let level = land.terrain.water([200.0, 215.0]).unwrap();
            let mut kit = Kit::default();
            let (stuff, wide, up, tint) = lot_width(&land.map.roads[0]).unwrap();
            land.low_bridge(&mut kit, &land.map.roads[0], stuff, wide, up, tint);
            let deck: Vec<Vec3> = kit.shapes[&stuff].triangles().flatten().collect();
            for y in 201..230 {
                let above = deck.iter().filter(|p| (p.z + y as f32).abs() < 1.6).map(|p| p.y).fold(f32::MIN, f32::max);
                assert!(above > level + 0.4, "{kind} at {y}: {above} over {level}");
            }
        }
    }

    #[test]
    fn a_lot_from_the_city_map_can_be_drawn_at_every_stage() {
        for used_for in [LotUse::Shops, LotUse::Homes] {
            let site = super::super::tests::made_up(used_for);
            let land = Land::of_lot(site.lot.as_ref().unwrap());
            assert!(land.surroundings().into_iter().flat_map(|k| k.shapes.into_values()).all(|s| s.mesh().count_vertices() > 0));
            let plan = Plan { buildings: 1, townhomes: site.townhomes.row, ..Plan::default() }.sensible(&site);
            let whole = if used_for == LotUse::Shops { plan.with_building(false) } else { plan.with_row(&site) };
            assert_eq!(whole.sensible(&site), whole, "there is room for more");
            for (phase, more) in [(Phase::Planned, None), (Phase::Building(3), None), (Phase::Building(12), None), (Phase::Building(19), None), (Phase::Done, None), (Phase::Done, Some((whole, 9))), (Phase::Done, Some((whole, 19)))] {
                let look = Look { plan, phase, shops: vec![Some([0.5; 3]); 8 * plan.buildings as usize], sold: 1, plaza: false, more };
                let kit = land.lot(&site, &look);
                assert!(phase != Phase::Planned || kit.shapes.contains_key(&Mat::Plain));
                assert!(kit.shapes.into_values().all(|s| s.mesh().count_vertices() > 0));
            }
        }
    }

    /// The map may still have a road across a lot. It is not drawn there, and cars turn around at the
    /// edge, however far apart the points of the road are.
    #[test]
    fn nobody_drives_across_a_lot() {
        let site = super::super::tests::made_up(LotUse::Shops);
        let lot = site.lot.as_ref().unwrap();
        let map = Land::of_lot(lot).map.clone();
        for line in [vec![[-200.0, 50.0], [-10.0, 50.0], [80.0, 50.0], [200.0, 50.0]], vec![[-390.0, 50.0], [200.0, 50.0]], vec![[-300.0, 40.0], [35.0, 50.0], [390.0, 60.0]]] {
            let mut map = map.clone();
            map.roads.push(Road { line, kind: "secondary".into(), name: None, lanes: None });
            assert_eq!(Land::new(map.clone()).drives.len(), 1);
            let land = Land::around(lot, map);
            let [west, east] = &land.drives[..] else { panic!("{} drives", land.drives.len()) };
            // Half a short piece can lie across the edge.
            let (west, east) = (west.line.last().unwrap().x, east.line[0].x);
            assert!((-10.0..=4.0).contains(&west) && (66.0..=80.0).contains(&east), "{west} {east}");
            let road = land.map.roads.last().unwrap();
            assert!(road.line.windows(2).filter(|w| land.shown(w)).all(|w| w[1][0] <= west + 0.01 || w[0][0] >= east - 0.01));
        }
    }

    /// A hilly place abroad: ponds lie at their own height, and the plot is dry land.
    #[test]
    fn a_place_in_new_zealand_can_be_drawn() {
        let land = Land::new(SiteMap::load(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sites/auckland-new-lynn").as_ref()).unwrap());
        assert!(land.map.drive_left && land.map.southern());
        assert_eq!(land.map.water.len(), land.map.water_level.len());
        assert!(land.map.water_level.iter().any(|&l| l > 10.0));
        assert!((28_000.0..31_000.0).contains(&area(&land.map.plot)));
        assert!(!land.map.plot.iter().any(|&p| land.wet(p)));
        assert!(land.surface([0.0, 0.0]) > 5.0);
        assert!(land.border().shapes.contains_key(&Mat::Plain));
        assert!(land.surroundings().iter().any(|k| k.shapes.contains_key(&Mat::Water)));
    }

    #[test]
    fn the_plot_can_be_drawn_at_every_stage() {
        let land = land();
        let site = Site::deep_creek();
        for keep_school in [false, true] {
            for (buildings, townhomes, flats) in [(1, 0, false), (2, 30, true), (3, 41, true)] {
                let plan = Plan { keep_school, buildings, townhomes, flats, ..Plan::default() };
                for phase in [Phase::Planned, Phase::Building(0), Phase::Building(9), Phase::Building(17), Phase::Done] {
                    let look = Look { plan, phase, shops: vec![Some([0.5; 3]); 8 * buildings as usize + 8], sold: 3, plaza: false, more: None };
                    let kit = land.project(site, &look);
                    assert!(kit.shapes.contains_key(&Mat::Leaves));
                    if phase == Phase::Done {
                        assert!(kit.shapes.contains_key(&Mat::Paving) && kit.shapes.contains_key(&Mat::Glass));
                        // And so can what is added later, at every step.
                        for whole in [plan.with_building(!flats), plan.with_row(site)].into_iter().filter(|&w| w.sensible(site) == w && w != plan) {
                            for k in [0, 7, 14, 20] {
                                land.project(site, &Look { more: Some((whole, k)), ..look.clone() });
                            }
                        }
                    }
                }
            }
        }
    }
}
