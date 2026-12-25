//! The neighborhood as it is, and the project on it as it goes from old school to village.

use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_4, FRAC_PI_8};

use bevy::prelude::*;
use life_towers::site::layout::{self, HOME, ON_ALLEY, WALK, in_row};
use life_towers::site::lots::Ground;
use life_towers::site::map::{self, Building, Lot, Point, Road, SiteMap, area, inside, middle};
use life_towers::site::{Layout, Plan, Site};

use super::kit::{Care, Dice, Kit, Mat, Openings, Tint, at};

const STEP: f32 = 10.0;
/// Height of the river, which rises and falls with the tide around here.
const RIVER: f32 = -0.55;
/// Trees and buildings nearer than this are drawn with more care.
const CLOSE: f32 = 430.0;
/// Height of a shop floor, and of a floor of flats above it.
pub const GROUND: f32 = 4.8;
pub const UPPER: f32 = 3.5;

const WHITE: Tint = [0.93, 0.92, 0.89];
const DARK: Tint = [0.16, 0.17, 0.18];
const PANE: Tint = [0.13, 0.17, 0.20];
/// A window with somebody home.
const LAMP: Tint = [1.0, 0.74, 0.36];
const CONCRETE: Tint = [0.72, 0.71, 0.68];
const PLYWOOD: Tint = [0.70, 0.58, 0.40];
const BRICK: Tint = [0.60, 0.37, 0.30];
/// The player's own roofs stand out from the neighbors'.
const SHOP_ROOF: Tint = [0.98, 0.76, 0.30];
const HOME_ROOF: Tint = [0.92, 0.36, 0.30];
const COUNTRY: Tint = [0.46, 0.64, 0.32];
/// Beyond the map.
const FOREST: Tint = [0.20, 0.38, 0.26];
const ROAD: Tint = [0.67, 0.63, 0.65];

fn level_of(map: &SiteMap, water: usize) -> f32 {
    map.water_level.get(water).copied().unwrap_or(RIVER)
}

/// The height of the water at a point, if there is any.
fn water_at(map: &SiteMap, p: Point) -> Option<f32> {
    map.water.iter().position(|w| inside(p, w)).map(|k| level_of(map, k))
}

pub struct Land {
    pub map: SiteMap,
    /// Heights at the corners of a grid of ten-metre squares, from the south-west.
    height: Vec<f32>,
    side: usize,
    /// Roads that cars use, with a height for every point.
    pub drives: Vec<(Vec<Vec3>, bool)>,
    /// An empty lot from the city map, for which there is no aerial photo.
    lot: Option<Ground>,
}

impl Land {
    pub fn new(map: SiteMap) -> Land {
        let side = (2.0 * map.half / STEP) as usize + 1;
        let g = &map.ground;
        let sample = |x: f32, y: f32| {
            let n = g.cells as f32 - 1.0;
            let (c, r) = (((x + map.half) / g.step - 0.5).clamp(0.0, n), ((map.half - y) / g.step - 0.5).clamp(0.0, n));
            let (c0, r0) = (c as usize, r as usize);
            let (c1, r1) = ((c0 + 1).min(g.cells - 1), (r0 + 1).min(g.cells - 1));
            let (a, b) = (c - c0 as f32, r - r0 as f32);
            let h = |r: usize, c: usize| g.height[r * g.cells + c];
            (h(r0, c0) * (1.0 - a) + h(r0, c1) * a) * (1.0 - b) + (h(r1, c0) * (1.0 - a) + h(r1, c1) * a) * b
        };
        let mut height = vec![0.0; side * side];
        for j in 0..side {
            for i in 0..side {
                let p = [i as f32 * STEP - map.half, j as f32 * STEP - map.half];
                let h = sample(p[0], p[1]);
                height[j * side + i] = water_at(&map, p).map_or(h.max(RIVER + 0.15), |level| h.min(level - 0.7));
            }
        }
        let mut land = Land { map, height, side, drives: Vec::new(), lot: None };
        land.drives = land.find_drives();
        land
    }

    /// An empty lot with everything around it, as it was downloaded.
    pub fn around(lot: &Ground, map: SiteMap) -> Land {
        Land { lot: Some(lot.clone()), ..Land::new(map) }
    }

    /// The ground of an empty lot from the city map, level and without neighbors.
    pub fn of_lot(lot: &Ground) -> Land {
        let roads = lot.streets.iter().map(|s| Road { line: s.1.clone(), kind: "street".into(), name: Some(s.0.clone()), lanes: None }).collect();
        let ground = map::Ground { step: 400.0, cells: 2, height: vec![0.0; 4] };
        Land::around(lot, SiteMap { name: String::new(), middle: None, drive_left: false, water_level: Vec::new(), half: 400.0, near: 400.0, plot: lot.ring.clone(), buildings: Vec::new(), roads, water: Vec::new(), places: Vec::new(), trees: Vec::new(), ground, credit: String::new(), release: String::new(), cover: None })
    }

    /// Height of the drawn ground, which is made of flat triangles.
    pub fn surface(&self, p: Point) -> f32 {
        let n = self.side as f32 - 1.001;
        let (x, y) = (((p[0] + self.map.half) / STEP).clamp(0.0, n), ((p[1] + self.map.half) / STEP).clamp(0.0, n));
        let (i, j) = (x as usize, y as usize);
        let (a, b) = (x - i as f32, y - j as f32);
        let h = |di: usize, dj: usize| self.height[(j + dj) * self.side + i + di];
        if a >= b { h(0, 0) + a * (h(1, 0) - h(0, 0)) + b * (h(1, 1) - h(1, 0)) } else { h(0, 0) + b * (h(0, 1) - h(0, 0)) + a * (h(1, 1) - h(0, 1)) }
    }

    fn base(&self, ring: &[Point]) -> f32 {
        ring.iter().map(|&p| self.surface(p)).fold(f32::MIN, f32::max) + 0.12
    }

    fn wet(&self, p: Point) -> bool {
        water_at(&self.map, p).is_some()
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

    fn find_drives(&self) -> Vec<(Vec<Vec3>, bool)> {
        let mut out = Vec::new();
        for r in &self.map.roads {
            let main = matches!(r.kind.as_str(), "trunk" | "primary" | "secondary" | "tertiary");
            if !main && r.kind != "residential" {
                continue;
            }
            let mut points: Vec<Point> = Vec::new();
            for w in r.line.windows(2) {
                let n = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / 8.0).ceil().max(1.0) as usize;
                points.extend((0..n).map(|k| k as f32 / n as f32).map(|t| [w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])]));
            }
            points.extend(r.line.last());
            points.retain(|p| p[0].abs() < self.map.half - 5.0 && p[1].abs() < self.map.half - 5.0);
            if points.len() < 4 {
                continue;
            }
            let level: Vec<Option<f32>> = points.iter().map(|&p| water_at(&self.map, p)).collect();
            let wet: Vec<bool> = level.iter().map(Option::is_some).collect();
            let raw: Vec<f32> = points.iter().zip(&level).map(|(&p, l)| l.map_or_else(|| self.surface(p) + 0.12, |l| l - RIVER + 2.6)).collect();
            // Bridges rise and fall gently.
            let smooth = |k: usize| {
                let (a, b) = (k.saturating_sub(5), (k + 5).min(raw.len() - 1));
                raw[a..=b].iter().sum::<f32>() / (b - a + 1) as f32
            };
            let near_water = |k: usize| wet[k.saturating_sub(5)..=(k + 5).min(wet.len() - 1)].contains(&true);
            out.push(((0..points.len()).map(|k| at(points[k], if near_water(k) { smooth(k).max(raw[k].min(2.0)) } else { raw[k] })).collect(), main));
        }
        out
    }

    /// A strip along a line, following the ground.
    fn strip(&self, kit: &mut Kit, m: Mat, line: &[Point], wide: f32, up: f32, tint: Tint) {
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
    fn patch(&self, kit: &mut Kit, m: Mat, lot: &Lot, up: f32, tint: Tint) {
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
        for (line, main) in &self.drives {
            self.bridge(squares.entry((99, 99)).or_default(), line, if *main { 13.0 } else { 7.5 });
        }
        if self.lot.is_none() {
            self.roads(squares.entry((98, 98)).or_default());
        }
        let mut out: Vec<Kit> = squares.into_values().collect();
        out.push(self.lot.as_ref().map_or_else(|| self.ground(), |lot| self.field(lot)));
        out
    }

    /// The ground without a photo: grass, woods and paving in their own colors, every road that is
    /// known, and the edge of the lot.
    fn field(&self, lot: &Ground) -> Kit {
        let mut kit = Kit::default();
        let (half, far) = (self.map.half, 14_000.0);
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
        let shape = kit.of(Mat::Land);
        let n = self.side;
        for j in 0..n {
            for i in 0..n {
                let p = [i as f32 * STEP - half, j as f32 * STEP - half];
                // A little of each neighbor, so that a wood does not end in steps.
                let near = [[-4.0, -4.0], [4.0, -4.0], [4.0, 4.0], [-4.0, 4.0]].map(|d: Point| color([p[0] + d[0], p[1] + d[1]]));
                let tint = std::array::from_fn(|c| near.iter().map(|t| t[c]).sum::<f32>() / 4.0);
                shape.vertex(at(p, self.surface(p)), Vec3::Y, Mat::Land.ground(), tint);
            }
        }
        for j in 0..n - 1 {
            for i in 0..n - 1 {
                let [a, b] = [j * n + i, (j + 1) * n + i].map(|k| k as u32);
                shape.triangle(a, a + 1, b + 1);
                shape.triangle(a, b + 1, b);
            }
        }
        for (x0, x1, y0, y1) in [(-far, far, half, far), (-far, far, -far, -half), (-far, -half, -half, half), (half, far, -half, half)] {
            kit.level(Mat::Land, &[at([x0, y0], 0.0), at([x1, y0], 0.0), at([x1, y1], 0.0), at([x0, y1], 0.0)], FOREST, true);
        }
        for (k, w) in self.map.water.iter().enumerate() {
            self.water(&mut kit, w, level_of(&self.map, k));
        }
        for r in &self.map.roads {
            // Wider roads lie on top of the ones that join them.
            let (stuff, wide, up, tint) = match r.kind.as_str() {
                "street" => (Mat::Plain, layout::ROAD, 0.39, ROAD),
                "motorway" | "trunk" | "primary" => (Mat::Plain, 13.0, 0.42, ROAD),
                "secondary" | "tertiary" => (Mat::Plain, 11.0, 0.41, ROAD),
                "residential" | "unclassified" | "living_street" => (Mat::Plain, 7.5, 0.40, ROAD),
                "service" => (Mat::Plain, 4.5, 0.34, ROAD),
                "footway" | "pedestrian" | "cycleway" | "path" | "sidewalk" => (Mat::Paving, 1.8, 0.30, CONCRETE),
                _ => continue,
            };
            for w in r.line.windows(2) {
                let [a, b] = [w[0], w[1]];
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                // The lot is empty, so a path across it is either old or on the wrong side of its edge.
                if ![a, b, mid].iter().any(|p| p[0].abs() > half - 5.0 || p[1].abs() > half - 5.0) && !inside(mid, &self.map.plot) {
                    self.strip(&mut kit, stuff, w, wide, up, tint);
                }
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

    /// Every road and driveway around, on the ground.
    fn roads(&self, kit: &mut Kit) {
        for r in &self.map.roads {
            let (wide, up) = match r.kind.as_str() {
                "trunk" | "primary" | "secondary" | "tertiary" => (13.0, 0.42),
                "residential" | "unclassified" | "trunk_link" | "tertiary_link" | "motorway_link" => (7.5, 0.38),
                "service" => (4.5, 0.34),
                _ => continue,
            };
            // The plot has driveways of its own.
            if wide < 5.0 && r.line.iter().any(|&p| inside(p, &self.map.plot)) {
                continue;
            }
            let edge = self.map.half - 5.0;
            for w in r.line.windows(2) {
                let middle = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
                let off = |p: Point| self.wet(p) || p[0].abs() > edge || p[1].abs() > edge;
                if !off(w[0]) && !off(w[1]) && !off(middle) {
                    self.strip(kit, Mat::Plain, w, wide, up, ROAD);
                }
            }
        }
    }

    fn water(&self, kit: &mut Kit, ring: &[Point], level: f32) {
        kit.level(Mat::Water, &ring.iter().map(|&p| at(p, level)).collect::<Vec<_>>(), [1.0; 3], true);
    }

    fn ground(&self) -> Kit {
        let mut kit = Kit::default();
        let half = self.map.half;
        let shape = kit.of(Mat::Land);
        let n = self.side;
        for j in 0..n {
            for i in 0..n {
                let p = [i as f32 * STEP - half, j as f32 * STEP - half];
                // The ground is close to level, and one shade of green is calmer than many.
                shape.vertex(at(p, self.surface(p)), Vec3::Y, Mat::Land.ground(), COUNTRY);
            }
        }
        for j in 0..n - 1 {
            for i in 0..n - 1 {
                let [a, b] = [j * n + i, (j + 1) * n + i].map(|k| k as u32);
                shape.triangle(a, a + 1, b + 1);
                shape.triangle(a, b + 1, b);
            }
        }
        for (k, w) in self.map.water.iter().enumerate() {
            self.water(&mut kit, w, level_of(&self.map, k));
        }
        // The country beyond the map.
        let far = 14_000.0;
        for (x0, x1, y0, y1) in [(-far, far, half, far), (-far, far, -far, -half), (-far, -half, -half, half), (half, far, -half, half)] {
            kit.level(Mat::Land, &[at([x0, y0], 0.0), at([x1, y0], 0.0), at([x1, y1], 0.0), at([x0, y1], 0.0)], FOREST, true);
        }
        kit
    }

    fn bridge(&self, kit: &mut Kit, line: &[Vec3], wide: f32) {
        for w in line.windows(2) {
            let ground = |p: Vec3| self.surface([p.x, -p.z]);
            if w[0].y - ground(w[0]) < 0.5 && w[1].y - ground(w[1]) < 0.5 {
                continue;
            }
            let side = (w[1] - w[0]).cross(Vec3::Y).normalize_or_zero() * wide / 2.0;
            let down = Vec3::Y * 0.7;
            let up = Vec3::Y * 0.9;
            let (a, b) = (w[0], w[1]);
            kit.quad(Mat::Asphalt, [a + side, b + side, b - side, a - side], [0.50, 0.50, 0.50]);
            for s in [side, -side] {
                let q = [a + s - down, b + s - down, b + s + up, a + s + up];
                kit.quad(Mat::Plain, q, CONCRETE);
                kit.quad(Mat::Plain, [q[1], q[0], q[3], q[2]], CONCRETE);
            }
        }
    }

    fn neighbor(&self, kit: &mut Kit, b: &Building) {
        kit.next();
        let ring = &b.outline;
        let c = middle(ring);
        let foot = self.base(ring);
        let size = area(ring).abs();
        let mut r = Dice((c[0] * 7.0 + c[1] * 131.0) as i32 as u32 | 1);
        r.next();
        let homely = size < 420.0 && !matches!(b.kind.as_str(), "commercial" | "retail" | "church" | "school");
        const ROOFS: [Tint; 6] = [[0.60, 0.50, 0.52], [0.50, 0.50, 0.60], [0.68, 0.57, 0.50], [0.57, 0.55, 0.60], [0.46, 0.50, 0.56], [0.74, 0.67, 0.62]];
        let roof = ROOFS[((c[0] * 3.1 + c[1] * 1.7).abs() as usize) % 6];
        let tint = if homely {
            [[0.93, 0.92, 0.88], [0.88, 0.85, 0.77], [0.74, 0.78, 0.82], [0.80, 0.74, 0.66], [0.70, 0.46, 0.38], [0.79, 0.82, 0.75]][(r.next() * 5.99) as usize]
        } else {
            [[0.82, 0.78, 0.70], [0.74, 0.52, 0.42], [0.86, 0.85, 0.82]][(r.next() * 2.99) as usize]
        };
        let top = foot + b.eaves.max(2.3);
        for k in 0..ring.len() {
            let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
            kit.quad(Mat::Boards, [at(p, foot - 1.0), at(q, foot - 1.0), at(q, top), at(p, top)], tint);
            // A few windows, some of them lit.
            let len = (q[0] - p[0]).hypot(q[1] - p[1]);
            let d = [(q[0] - p[0]) / len, (q[1] - p[1]) / len];
            for i in 0..(len / 3.6) as usize {
                let t = (i as f32 + 0.5) * len / (len / 3.6).floor();
                let on = |s: f32, y: f32| at([p[0] + d[0] * (t + s) + d[1] * 0.05, p[1] + d[1] * (t + s) - d[0] * 0.05], y);
                let (stuff, shade) = if r.next() < 0.35 { (Mat::Light, LAMP) } else { (Mat::Glass, PANE) };
                let (low, high) = (foot + 0.9, (foot + 2.2).min(top - 0.1));
                kit.small(|kit| kit.quad(stuff, [on(-0.6, low), on(0.6, low), on(0.6, high), on(-0.6, high)], shade));
            }
        }
        let rise = b.ridge - b.eaves;
        let long = (0..ring.len()).map(|k| (ring[k], ring[(k + 1) % ring.len()])).max_by(|a, b| {
            let l = |e: &(Point, Point)| (e.1[0] - e.0[0]).hypot(e.1[1] - e.0[1]);
            l(a).total_cmp(&l(b))
        });
        let Some((a, z)) = long else { return };
        let turn = (z[1] - a[1]).atan2(z[0] - a[0]);
        let (s, co) = turn.sin_cos();
        let local: Vec<Point> = ring.iter().map(|p| [p[0] * co + p[1] * s, p[1] * co - p[0] * s]).collect();
        let edge = |k: usize, f: fn(f32, f32) -> f32, start: f32| local.iter().map(|p| p[k]).fold(start, f);
        let (x0, x1, y0, y1) = (edge(0, f32::min, 1e9), edge(0, f32::max, -1e9), edge(1, f32::min, 1e9), edge(1, f32::max, -1e9));
        let boxed = size / ((x1 - x0) * (y1 - y0)).max(1.0);
        if rise > 0.7 && boxed > 0.8 {
            let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let (mut l, mut d, mut t) = (x1 - x0, y1 - y0, turn.to_degrees());
            if d > l {
                (l, d, t) = (d, l, t + 90.0);
            }
            let lot = Lot { at: [mx * co - my * s, my * co + mx * s], long: l, deep: d, turn: t };
            let rise = rise.min(d * 0.55);
            let (u, v, over) = (l / 2.0, d / 2.0, 0.4);
            let (uo, vo, low) = (u + over, v + over, top - rise * over / v);
            // Some roofs slope at the ends too.
            let hip = if r.next() < 0.4 { v.min(u * 0.8) } else { 0.0 };
            let p = |a: f32, b: f32| lot.point(a, b);
            let put = |kit: &mut Kit, q: [(Point, f32); 4]| kit.quad(Mat::Shingle, q.map(|(p, y)| at(p, y)), roof);
            let (hi, ru) = (top + rise, if hip > 0.0 { u - hip } else { uo });
            put(kit, [(p(-uo, -vo), low), (p(uo, -vo), low), (p(ru, 0.0), hi), (p(-ru, 0.0), hi)]);
            put(kit, [(p(uo, vo), low), (p(-uo, vo), low), (p(-ru, 0.0), hi), (p(ru, 0.0), hi)]);
            for e in [1.0f32, -1.0] {
                if hip > 0.0 {
                    put(kit, [(p(uo * e, -vo * e), low), (p(uo * e, vo * e), low), (p(ru * e, 0.0), hi), (p(ru * e, 0.0), hi)]);
                } else {
                    let q = [at(p(u * e, -v * e), top), at(p(u * e, v * e), top), at(p(u * e, 0.0), hi)];
                    kit.quad(Mat::Boards, [q[0], q[1], q[2], q[2]], tint);
                }
            }
        } else {
            let lip = if homely { 0.0 } else { 0.6 };
            kit.level(Mat::Shingle, &ring.iter().map(|&p| at(p, top)).collect::<Vec<_>>(), roof, false);
            for k in 0..ring.len() {
                let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
                if lip > 0.0 {
                    kit.quad(Mat::Plain, [at(p, top), at(q, top), at(q, top + lip), at(p, top + lip)], CONCRETE);
                    kit.quad(Mat::Plain, [at(q, top), at(p, top), at(p, top + lip), at(q, top + lip)], CONCRETE);
                }
            }
        }
    }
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

    fn progress(&self) -> f32 {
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
        kit.next();
        let ring = &b.outline;
        let foot = self.base(ring);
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
        kit.next();
        let lot = layout::SCHOOL;
        let c = lot.corners();
        let foot = self.base(&c);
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
            self.awnings(kit, &lot, foot + 0.6, 5.2, &look.shops[..look.shops.len().min(8)], 3.2);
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

    fn awnings(&self, kit: &mut Kit, lot: &Lot, foot: f32, high: f32, tenants: &[Option<Tint>], out: f32) {
        let step = lot.long / 8.0;
        for (x, tenant) in tenants.iter().enumerate() {
            let Some(tint) = tenant else { continue };
            let u = (x as f32 + 0.5) * step - lot.long / 2.0;
            for s in [-1.0f32, 1.0] {
                let v = s * lot.deep / 2.0;
                let w = step * 0.42 * -s;
                let y = foot + high - 1.35;
                let reach = v + s * out.min(1.6);
                let q = [at(lot.point(u - w, reach), y - 0.55), at(lot.point(u + w, reach), y - 0.55), at(lot.point(u + w, v), y + 0.2), at(lot.point(u - w, v), y + 0.2)];
                let shade = tint.map(|c| c * 0.82);
                kit.quad(Mat::Plain, q, shade);
                kit.quad(Mat::Plain, [q[1], q[0], q[3], q[2]], shade.map(|c| c * 0.7));
                let drop = Vec3::Y * 0.28;
                kit.quad(Mat::Plain, [q[0] - drop, q[1] - drop, q[1], q[0]], shade);
                // The shop's sign.
                kit.block(Mat::Plain, &Lot { at: lot.point(u, v + s * 0.10), long: step * 0.62, deep: 0.16, turn: lot.turn }, y + 0.42, y + 1.08, DARK);
                kit.block(Mat::Plain, &Lot { at: lot.point(u, v + s * 0.19), long: step * 0.44, deep: 0.06, turn: lot.turn }, y + 0.62, y + 0.88, tint.map(|c| 0.35 + 0.65 * c));
            }
        }
    }

    /// Shops with flats above, made to look like buildings of different ages side by side.
    fn shops(&self, kit: &mut Kit, building: usize, lot: &Lot, flats: bool, look: &Look, hall: bool) {
        kit.next();
        let foot = self.base(&lot.corners());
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
        for k in 0..4 {
            let (stuff, tint, brow) = looks[(k + building * 2) % 6];
            // Every other front stands a little forward.
            let l = Lot { at: lot.point((k as f32 + 0.5) * part - lot.long / 2.0, 0.0), long: part, deep: lot.deep - 0.7 * (k % 2) as f32, turn: lot.turn };
            let c = l.corners();
            let roof = foot + GROUND + if flats { UPPER } else { 0.0 };
            for i in 0..4 {
                let (a, b) = (c[i], c[(i + 1) % 4]);
                kit.wall(Mat::Plain, a, b, foot - 1.0, foot, CONCRETE);
                if i % 2 == 0 {
                    let o = Openings { count: 2, width: part / 2.0 - 1.1, sill: 0.45, head: 3.25, panes: (4, 1), frame: DARK };
                    kit.windowed(stuff, a, b, foot, foot + GROUND, tint, o, |w| {
                        let bay = 2 * k + if i == 0 { w } else { 1 - w };
                        if tenants[bay].is_some() { (Mat::Light, LAMP) } else { (Mat::Plain, [0.80, 0.74, 0.62]) }
                    });
                    if flats {
                        let o = Openings { count: 4, width: 1.5, sill: 0.35, head: 2.65, panes: (2, 2), frame: if tint[0] > 0.8 { DARK } else { WHITE } };
                        kit.windowed(stuff, a, b, foot + GROUND, roof, tint, o, |w| if (w * 5 + k * 3 + i + building) % 7 < 3 { (Mat::Light, LAMP) } else { (Mat::Glass, PANE) });
                    }
                } else {
                    kit.wall(stuff, a, b, foot, roof, tint);
                }
                kit.wall(stuff, a, b, roof, roof + brow, tint);
                kit.quad(Mat::Plain, [at(b, roof), at(a, roof), at(a, roof + brow), at(b, roof + brow)], CONCRETE);
            }
            let cap = Lot { long: l.long + 0.1, deep: l.deep + 0.5, ..l };
            for s in [-1.0f32, 1.0] {
                kit.block(Mat::Plain, &Lot { at: cap.point(0.0, s * (cap.deep / 2.0 - 0.25)), long: cap.long, deep: 0.55, turn: cap.turn }, roof + brow, roof + brow + 0.22, if tint[0] > 0.8 { DARK } else { WHITE });
                if flats {
                    for u in [-part / 4.0, part / 4.0] {
                        kit.small(|kit| self.balcony(kit, &l, u, s, foot + GROUND + 0.1));
                    }
                }
            }
            kit.quad(Mat::Shingle, c.map(|q| at(q, roof + 0.02)), SHOP_ROOF);
            kit.block(Mat::Metal, &Lot { at: l.point(2.0, 1.5), long: 2.4, deep: 1.6, turn: l.turn }, roof, roof + 1.2, [0.70, 0.72, 0.73]);
        }
        self.awnings(kit, lot, foot, GROUND, &tenants, 1.5);
        if building == 0 && hall {
            // The market hall has a lantern on its roof, to be seen from the highway.
            let y = foot + GROUND + if flats { UPPER } else { 0.0 };
            let tower = Lot { at: lot.at, long: 4.6, deep: 4.6, turn: lot.turn };
            kit.block(Mat::Boards, &tower, y, y + 3.4, WHITE);
            let c = tower.corners();
            let o = Openings { count: 2, width: 1.5, sill: 0.4, head: 2.2, panes: (2, 2), frame: WHITE };
            for i in 0..4 {
                kit.windowed(Mat::Boards, c[i], c[(i + 1) % 4], y + 3.4, y + 6.2, WHITE, o, |_| (Mat::Light, LAMP));
            }
            kit.gable(Mat::Metal, &tower, y + 6.2, y + 8.8, 0.5, HOME_ROOF, (Mat::Boards, WHITE));
        }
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
        kit.next();
        let foot = self.base(&lot.corners()) + 0.25;
        let n = in_row(lot) as usize;
        let before = before as usize;
        let w = HOME;
        let (floor, eaves) = (3.0, foot + 6.1);
        let walls: [(Mat, Tint); 6] =
            [(Mat::Boards, [0.94, 0.93, 0.90]), (Mat::Boards, [0.60, 0.68, 0.72]), (Mat::Brick, [0.74, 0.44, 0.35]), (Mat::Boards, [0.71, 0.74, 0.65]), (Mat::Boards, [0.86, 0.80, 0.69]), (Mat::Brick, [0.93, 0.91, 0.87])];
        let doors: [Tint; 4] = [[0.52, 0.16, 0.14], [0.14, 0.26, 0.36], [0.17, 0.30, 0.23], [0.80, 0.60, 0.22]];
        kit.gable(Mat::Shingle, lot, eaves, eaves + 3.3, 0.45, HOME_ROOF, (Mat::Boards, walls[index % 6].1));
        for h in 0..n {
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
            // Every other home has a gable of its own over the front.
            if h % 2 == 0 {
                let g = Lot { at: l.point(0.0, -l.deep / 4.0), long: l.deep / 2.0 + 0.3, deep: w * 0.8, turn: l.turn - 90.0 };
                kit.gable(Mat::Shingle, &g, eaves, eaves + 2.6, 0.3, HOME_ROOF, (stuff, tint));
            }
            // The garage is on the alley, or beside the front door where there is no alley.
            let (side, along, drive) = if index < ON_ALLEY { (1.0, -w / 5.0, 5.5) } else { (-1.0, w / 5.0, 9.1) };
            let wall = l.deep / 2.0;
            kit.block(Mat::Plain, &Lot { at: l.point(along, side * (wall + 0.05)), long: 2.7, deep: 0.12, turn: l.turn }, foot, foot + 2.3, WHITE);
            let sold = ((before + h) as u32) < look.sold;
            if sold && (h + index) % 3 != 1 {
                let spot = Lot { at: l.point(along, side * (wall + 3.0)), long: 4.4, deep: 1.8, turn: l.turn + 90.0 };
                self.car(kit, &spot, (h * 7 + index * 3) as u32);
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
        // A round fountain in the middle.
        let ring = |r: f32, k: usize| l.point(r * (k as f32 * FRAC_PI_8).cos(), r * (k as f32 * FRAC_PI_8).sin());
        for k in 0..16 {
            let (a, b, c, d) = (ring(3.2, k), ring(3.2, k + 1), ring(2.8, k + 1), ring(2.8, k));
            let f = y(l.at);
            kit.wall(Mat::Plain, a, b, f, f + 0.55, CONCRETE);
            kit.quad(Mat::Plain, [at(a, f + 0.55), at(b, f + 0.55), at(c, f + 0.55), at(d, f + 0.55)], WHITE);
            kit.quad(Mat::Glass, [at(d, f + 0.42), at(c, f + 0.42), at(l.at, f + 0.42), at(l.at, f + 0.42)], [0.20, 0.32, 0.36]);
        }
        kit.block(Mat::Plain, &Lot { at: l.at, long: 0.6, deep: 0.6, turn: 0.0 }, y(l.at), y(l.at) + 1.5, WHITE);
        for (i, u) in [-22.0, -15.0, -8.0, 8.0, 15.0].into_iter().enumerate() {
            for v in [-6.0, 6.0] {
                let p = l.point(u, v);
                kit.tree(at(p, y(p)), 6.2, Care::Close, (i * 17) as u32 + (v + 9.0) as u32);
                kit.block(Mat::Plain, &Lot { at: l.point(u + 2.6, v), long: 1.8, deep: 0.5, turn: l.turn }, y(p) + 0.38, y(p) + 0.46, PLYWOOD);
                for e in [-0.7, 0.7] {
                    kit.block(Mat::Plain, &Lot { at: l.point(u + 2.6 + e, v), long: 0.1, deep: 0.45, turn: l.turn }, y(p), y(p) + 0.38, DARK);
                }
            }
        }
        if lively {
            // Café tables and market stalls.
            let bright: [Tint; 4] = [[0.95, 0.24, 0.18], [0.99, 0.97, 0.90], [0.10, 0.62, 0.90], [1.0, 0.80, 0.12]];
            for k in 0..8 {
                let p = l.point(-21.0 + 6.0 * k as f32, if k % 2 == 0 { -1.8 } else { 2.2 });
                if (p[0] - l.at[0]).hypot(p[1] - l.at[1]) < 5.0 {
                    continue;
                }
                let f = y(p);
                kit.bar(Mat::Plain, at(p, f), at(p, f + 2.5), 0.07, DARK);
                kit.block(Mat::Plain, &Lot { at: p, long: 1.1, deep: 1.1, turn: 20.0 * k as f32 }, f + 0.70, f + 0.75, WHITE);
                for i in 0..8 {
                    let q = |i: i32| [p[0] + 1.5 * (i as f32 * FRAC_PI_4).cos(), p[1] + 1.5 * (i as f32 * FRAC_PI_4).sin()];
                    let (a, b, top) = (at(q(i), f + 2.2), at(q(i + 1), f + 2.2), at(p, f + 2.75));
                    kit.quad(Mat::Plain, [a, b, top, top], bright[k % 4]);
                    kit.quad(Mat::Plain, [b, a, top, top], bright[k % 4].map(|c| c * 0.6));
                }
            }
        }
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
                self.car(kit, &Lot { long: 4.4, deep: 1.8, turn: l.turn + 90.0, ..*l }, k as u32 * 31 + 7);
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
        kit.level(Mat::Water, &layout::POND.map(|p| at(p, self.surface(p) + 0.35)), [1.0; 3], true);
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
        kit.bar(Mat::Metal, at(p, y), at(p, y + 4.2), 0.12, DARK);
        kit.block(Mat::Light, &Lot { at: p, long: 0.5, deep: 0.5, turn: 0.0 }, y + 4.2, y + 4.6, LAMP);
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
fn nearest(p: Point, ring: &[Point]) -> Point {
    let on = |k: usize| {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
        [a[0] + t * dx, a[1] + t * dy]
    };
    let far = |q: &Point| (q[0] - p[0]).hypot(q[1] - p[1]);
    (0..ring.len()).map(on).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(p)
}

/// A car pointing along the lot.
pub fn car(kit: &mut Kit, l: &Lot, y: f32, seed: u32) {
    kit.small(|kit| car_parts(kit, l, y, seed));
}

fn car_parts(kit: &mut Kit, l: &Lot, y: f32, seed: u32) {
    let paint: [Tint; 8] = [[0.93, 0.90, 0.88], [0.20, 0.20, 0.26], [0.66, 0.67, 0.72], [0.93, 0.90, 0.88], [0.80, 0.22, 0.24], [0.20, 0.42, 0.62], [0.18, 0.56, 0.56], [0.93, 0.66, 0.24]];
    let tint = paint[(Dice(seed.wrapping_mul(2_654_435_761) | 1).next() * 7.99) as usize];
    let (m, black) = (Mat::Plain, [0.05, 0.05, 0.08]);
    let p = |u: f32, v: f32, h: f32| at(l.point(u, v), y + h);
    let body = Lot { long: 4.4, deep: 1.8, ..*l };
    kit.block(m, &body, y + 0.32, y + 0.88, tint);
    let (a, b, c, d) = (-1.75, 1.05, -1.15, 0.30);
    let (low, top, w, n) = (0.88, 1.42, 0.84, 0.68);
    kit.quad(m, [p(a, -w, low), p(b, -w, low), p(d, -n, top), p(c, -n, top)], black);
    kit.quad(m, [p(b, w, low), p(a, w, low), p(c, n, top), p(d, n, top)], black);
    kit.quad(m, [p(b, -w, low), p(b, w, low), p(d, n, top), p(d, -n, top)], black);
    kit.quad(m, [p(a, w, low), p(a, -w, low), p(c, -n, top), p(c, n, top)], black);
    kit.quad(m, [p(c, -n, top), p(d, -n, top), p(d, n, top), p(c, n, top)], tint);
    for (u, v) in [(-1.35, -0.82), (1.35, -0.82), (-1.35, 0.82), (1.35, 0.82)] {
        for k in 0..8 {
            let q = |k: i32, e: f32| p(u + 0.33 * (k as f32 * FRAC_PI_4).cos(), v + e, 0.33 + 0.33 * (k as f32 * FRAC_PI_4).sin());
            let s = if v < 0.0 { 1.0 } else { -1.0 };
            kit.quad(m, [q(k, -0.1), q(k + 1, -0.1), q(k + 1, 0.1), q(k, 0.1)], black);
            let hub = p(u, v - 0.1 * s, 0.33);
            let (e, f) = (q(k, -0.1 * s), q(k + 1, -0.1 * s));
            kit.quad(m, if s > 0.0 { [e, f, hub, hub] } else { [f, e, hub, hub] }, black);
        }
    }
}

/// Somebody out for a walk, facing along x.
pub fn person(kit: &mut Kit, seed: u32) {
    kit.small(|kit| person_parts(kit, seed));
}

fn person_parts(kit: &mut Kit, seed: u32) {
    let mut r = Dice(seed.wrapping_mul(747_796_405) | 1);
    let mut pick = |c: &[Tint]| c[(r.next() * (c.len() as f32 - 0.01)) as usize];
    let shirt = pick(&[[0.95, 0.22, 0.18], [0.10, 0.50, 0.92], [0.98, 0.96, 0.90], [0.12, 0.70, 0.34], [1.0, 0.80, 0.12], [0.55, 0.30, 0.75]]);
    let legs = pick(&[[0.18, 0.22, 0.32], [0.24, 0.23, 0.22], [0.55, 0.49, 0.40]]);
    let skin = pick(&[[0.90, 0.72, 0.60], [0.62, 0.43, 0.32], [0.42, 0.28, 0.20], [0.80, 0.60, 0.46]]);
    let l = |x: f32, y: f32, long: f32, deep: f32| Lot::new(x, y, long, deep, 0.0);
    for s in [-0.1, 0.1] {
        kit.block(Mat::Plain, &l(0.0, s, 0.17, 0.15), 0.0, 0.84, legs);
        kit.block(Mat::Plain, &l(0.0, s * 2.6, 0.12, 0.10), 0.82, 1.40, shirt);
    }
    kit.block(Mat::Plain, &l(0.0, 0.0, 0.24, 0.40), 0.82, 1.44, shirt);
    kit.block(Mat::Plain, &l(0.02, 0.0, 0.20, 0.17), 1.48, 1.74, skin);
}

#[cfg(test)]
mod tests {
    use super::*;
    use life_towers::city::LotUse;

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
