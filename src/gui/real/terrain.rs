//! The shape of the ground, with its rivers and lakes lying in it. Away from water the ground is a grid
//! of ten-metre squares. Along every shore the squares are cut finer, so that the banks slope down to the
//! water and go on below it, and the ground itself decides where the water ends.

use bevy::math::Vec3;
use life_towers::site::layout;
use life_towers::site::map::{Point, SiteMap, area, inside};

use super::kit::{Kit, Mat, Tint, at};

/// The ground is made of squares this wide, and of this many smaller ones each way along a shore.
pub const STEP: f32 = 10.0;
const FINE: usize = 4;
const SMALL: f32 = STEP / FINE as f32;
const CORNERS: usize = (FINE + 1) * (FINE + 1);
/// Height of a river at sea level, which rises and falls with the tide.
pub const RIVER: f32 = -0.55;
/// How far a bank reaches inland, and how far from a shore the ground is drawn finely.
const BANK: f32 = 12.0;
const NEAR: f32 = 15.0;
/// The ground at a bank is at least this much above the water.
const DRY: f32 = 0.45;
/// How deep the water gets. Nobody sees the bottom, but it has to be below the surface.
const DEEP: f32 = 1.6;
/// Level ground around a lot runs into the land beside it over this distance.
const GRADE: f32 = 30.0;
/// The steepest a lot is left when it is made level: 2 metres in 100.
const STEEP: f32 = 0.02;

const SHALLOW: Tint = [4.0, 1.34, 1.14];
const MIDDLE: Tint = [0.85, 0.90, 0.96];
const MUD: Tint = [0.62, 0.57, 0.36];
/// Beyond the map.
const FOREST: Tint = [0.20, 0.38, 0.26];

fn mix(a: Tint, b: Tint, t: f32) -> Tint {
    std::array::from_fn(|k| a[k] + t * (b[k] - a[k]))
}

/// From 0 to 1, slowly at both ends.
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// One square along a shore. In each corner of the small squares: the height of the ground, how far the
/// shore is (less than zero in the water), and how high the water is.
struct Shore {
    height: [f32; CORNERS],
    off: [f32; CORNERS],
    level: [f32; CORNERS],
}

pub struct Terrain {
    half: f32,
    /// Corners along one side of the map.
    side: usize,
    /// Heights at the corners of the big squares, from the south-west.
    height: Vec<f32>,
    /// Height of the water at the same corners, where there is any.
    water: Vec<Option<f32>>,
    /// For every big square the shore in it, if there is one.
    which: Vec<Option<u32>>,
    shores: Vec<Shore>,
}

/// A height between the corners of a square that is cut in two from its south-west corner.
fn slant(a: f32, b: f32, h: [f32; 4]) -> f32 {
    let [sw, se, nw, ne] = h;
    if a >= b { sw + a * (se - sw) + b * (ne - se) } else { sw + b * (nw - sw) + a * (ne - nw) }
}

/// The measured heights, at any point.
fn measured(map: &SiteMap, p: Point) -> f32 {
    let g = &map.ground;
    let n = g.cells as f32 - 1.0;
    let (c, r) = (((p[0] + map.half) / g.step - 0.5).clamp(0.0, n), ((map.half - p[1]) / g.step - 0.5).clamp(0.0, n));
    let (c0, r0) = (c as usize, r as usize);
    let (c1, r1) = ((c0 + 1).min(g.cells - 1), (r0 + 1).min(g.cells - 1));
    let (a, b) = (c - c0 as f32, r - r0 as f32);
    let h = |r: usize, c: usize| g.height[r * g.cells + c];
    (h(r0, c0) * (1.0 - a) + h(r0, c1) * a) * (1.0 - b) + (h(r1, c0) * (1.0 - a) + h(r1, c1) * a) * b
}

/// Pieces of a line, each at most this long.
fn pieces(a: Point, b: Point, most: f32) -> impl Iterator<Item = [Point; 2]> {
    let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / most).ceil().max(1.0);
    let spot = move |k: usize| [a[0] + (b[0] - a[0]) * k as f32 / n, a[1] + (b[1] - a[1]) * k as f32 / n];
    (0..n as usize).map(move |k| [spot(k), spot(k + 1)])
}

/// The map as a grid of the smallest squares, while the ground is being made.
struct Sheet {
    half: f32,
    side: usize,
}

impl Sheet {
    fn spot(&self, i: usize, j: usize) -> Point {
        [i as f32 * SMALL - self.half, j as f32 * SMALL - self.half]
    }

    /// Everything within a distance of a piece of a line.
    fn around(&self, w: &[Point; 2], reach: f32, mut tell: impl FnMut(usize, f32)) {
        let span = |axis: usize| {
            let (low, high) = (w[0][axis].min(w[1][axis]) - reach, w[0][axis].max(w[1][axis]) + reach);
            let place = |v: f32| ((v + self.half) / SMALL).clamp(0.0, self.side as f32) as usize;
            place(low + SMALL)..(place(high) + 1).min(self.side)
        };
        for j in span(1) {
            for i in span(0) {
                let d = layout::along(self.spot(i, j), w);
                if d < reach {
                    tell(j * self.side + i, d);
                }
            }
        }
    }

    /// Every corner inside an outline.
    fn fill(&self, ring: &[Point], mut tell: impl FnMut(usize)) {
        let (low, high) = ring.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        let row = |y: f32| ((y + self.half) / SMALL).ceil().clamp(0.0, self.side as f32) as usize;
        for j in row(low - SMALL)..row(high + 2.0 * SMALL).min(self.side) {
            // Water that is cut off at the edge of the map covers the edge too.
            let y = (j as f32 * SMALL - self.half).clamp(0.6 - self.half, self.half - 0.6);
            let mut cuts: Vec<f32> = (0..ring.len()).map(|k| (ring[k], ring[(k + 1) % ring.len()])).filter(|(a, b)| (a[1] > y) != (b[1] > y)).map(|(a, b)| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])).collect();
            cuts.sort_by(f32::total_cmp);
            for c in cuts.chunks_exact(2) {
                let end = if c[1] > self.half - 0.6 { self.side } else { row(c[1]) };
                (row(c[0])..end).for_each(|i| tell(j * self.side + i));
            }
        }
    }
}

/// The nearly level ground a lot is given before anything is built on it: its height in the middle, and
/// how much it rises to the east and to the north.
fn graded(map: &SiteMap) -> impl Fn(Point) -> f32 + use<> {
    let ring = &map.plot;
    let mut spots: Vec<Point> = ring.clone();
    let (low, high) = ring.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(a, b), p| ([a[0].min(p[0]), a[1].min(p[1])], [b[0].max(p[0]), b[1].max(p[1])]));
    for j in 0..12 {
        for i in 0..12 {
            let p = [low[0] + (high[0] - low[0]) * (i as f32 + 0.5) / 12.0, low[1] + (high[1] - low[1]) * (j as f32 + 0.5) / 12.0];
            if inside(p, ring) {
                spots.push(p);
            }
        }
    }
    let n = spots.len().max(1) as f32;
    let c = [0, 1].map(|k| spots.iter().map(|p| p[k]).sum::<f32>() / n);
    let h = spots.iter().map(|&p| measured(map, p)).sum::<f32>() / n;
    // The plane that fits best.
    let (mut xx, mut xy, mut yy, mut xh, mut yh) = (1e-3, 0.0, 1e-3, 0.0, 0.0);
    for &p in &spots {
        let (x, y, z) = (p[0] - c[0], p[1] - c[1], measured(map, p) - h);
        (xx, xy, yy, xh, yh) = (xx + x * x, xy + x * y, yy + y * y, xh + x * z, yh + y * z);
    }
    let whole = xx * yy - xy * xy;
    let (mut e, mut n) = ((xh * yy - yh * xy) / whole, (yh * xx - xh * xy) / whole);
    let much = e.hypot(n);
    if !much.is_finite() {
        (e, n) = (0.0, 0.0);
    } else if much > STEEP {
        (e, n) = (e * STEEP / much, n * STEEP / much);
    }
    move |p| h + e * (p[0] - c[0]) + n * (p[1] - c[1])
}

/// Roads that are carried over a stream in a pipe, and what is built up below them.
fn wide_road(kind: &str) -> Option<f32> {
    Some(match kind {
        "street" | "motorway" | "trunk" | "primary" | "secondary" | "tertiary" => 6.5,
        "residential" | "unclassified" | "living_street" => 3.8,
        "service" => 2.6,
        _ => return None,
    })
}

impl Terrain {
    /// `lot` says that the plot is an empty lot from the city map, which is made level.
    pub fn new(map: &SiteMap, lot: bool) -> Terrain {
        let half = map.half;
        let side = (2.0 * half / STEP) as usize + 1;
        let sheet = Sheet { half, side: (side - 1) * FINE + 1 };
        let all = sheet.side * sheet.side;
        let known = map.ground.cells > 2;

        let level_ground = lot.then(|| graded(map));
        let edge: Vec<Point> = map.plot.iter().chain(map.plot.first()).copied().collect();
        let reach = edge.iter().fold(0.0f32, |m, p| m.max(p[0].hypot(p[1]))) + GRADE;
        let raw = |p: Point| {
            let h = measured(map, p);
            let Some(flat) = level_ground.as_ref().filter(|_| p[0].hypot(p[1]) < reach) else { return h };
            let far = if inside(p, &map.plot) { 0.0 } else { (layout::along(p, &edge) / GRADE).min(1.0) };
            let t = smooth(far);
            flat(p) * (1.0 - t) + h * t
        };
        let mut road = vec![false; all];
        for r in &map.roads {
            if let Some(wide) = wide_road(&r.kind) {
                for w in r.line.windows(2) {
                    pieces(w[0], w[1], 40.0).for_each(|w| sheet.around(&w, wide + 1.5, |c, _| road[c] = true));
                }
            }
        }

        // How far the nearest shore is, and how high the water is there.
        let (mut off, mut level) = (vec![f32::MAX; all], vec![f32::NAN; all]);
        let mut wet = vec![false; all];
        let height_of = |k: usize| map.water_level.get(k).copied().unwrap_or(RIVER);
        for (k, ring) in map.water.iter().enumerate() {
            sheet.fill(ring, |c| {
                // The biggest comes first, and smaller ones that lie on top of it are part of it.
                if !wet[c] {
                    wet[c] = true;
                    if !map.water_in_ground {
                        level[c] = height_of(k);
                    }
                }
            });
        }
        let boxes: Vec<[f32; 4]> = map.water.iter().map(|r| r.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])).collect();
        let in_water = |p: Point| map.water.iter().zip(&boxes).any(|(r, b)| p[0] >= b[0] && p[1] >= b[1] && p[0] <= b[2] && p[1] <= b[3] && inside(p, r));
        for (k, ring) in map.water.iter().enumerate() {
            // A ditch between two rows of corners would be lost, so it is made as wide as a small square.
            let around: f32 = (0..ring.len()).map(|k| { let (a, b) = (ring[k], ring[(k + 1) % ring.len()]); (b[0] - a[0]).hypot(b[1] - a[1]) }).sum();
            let more = ((SMALL * 1.45 - 2.0 * area(ring).abs() / around.max(1.0)) / 2.0).max(0.0);
            for (n, &a) in ring.iter().enumerate() {
                let b = ring[(n + 1) % ring.len()];
                for w in pieces(a, b, 5.0) {
                    let long = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                    if long < 1e-3 {
                        continue;
                    }
                    // A line with water on both sides, or at the edge of the map, is not a shore.
                    let (x, y) = ((w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0);
                    let (dx, dy) = ((w[1][1] - w[0][1]) / long * 0.3, (w[0][0] - w[1][0]) / long * 0.3);
                    let left = in_water([x - dx, y - dy]);
                    if x.abs().max(y.abs()) > half - 0.5 || in_water([x + dx, y + dy]) && left {
                        continue;
                    }
                    // The measurements at a shore are half those of the bank, so look a little further out.
                    let way = if left { -1.0 } else { 1.0 } / 0.3;
                    let water = if map.water_in_ground { [0.0, 5.0, 10.0].map(|m| [x + dx * way * m, y + dy * way * m]).into_iter().filter(|&p| in_water(p)).map(|p| measured(map, p)).fold(measured(map, [x, y]), f32::min) } else { height_of(k) };
                    sheet.around(&w, NEAR, |c, d| {
                        let d = if wet[c] || road[c] { d } else { d - more };
                        if d < off[c] {
                            off[c] = d;
                            if !wet[c] || map.water_in_ground {
                                level[c] = water;
                            }
                        }
                    });
                }
            }
        }
        for c in 0..all {
            if wet[c] {
                off[c] = if off[c] == f32::MAX { -NEAR } else { -off[c] };
            }
        }

        for s in &map.streams {
            for w in s.line.windows(2).flat_map(|w| pieces(w[0], w[1], 5.0)) {
                let m = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
                // Where the land is lowered for a lot, a stream beside it is lowered as well.
                let water = if known { measured(map, m).min(raw(m)) } else { -0.3 };
                sheet.around(&w, NEAR + s.wide / 2.0, |c, d| {
                    let d = d - s.wide / 2.0;
                    if d < NEAR && d < off[c] {
                        off[c] = if road[c] { d.max(0.5) } else { d };
                        level[c] = water;
                    }
                });
            }
        }

        // Far from the shore, on a map with measured rivers, the ground is as high as their water.
        let level_at = |c: usize, p: Point| if level[c].is_nan() { measured(map, p) } else { level[c] };
        let ground = |c: usize, p: Point| -> f32 {
            let d = off[c];
            // Low ground far from any river stays dry too, or a tide would seem to have come in.
            let h = if map.water_in_ground || !map.water_level.is_empty() { raw(p) } else { raw(p).max(RIVER + 0.15) };
            if d == f32::MAX {
                return h;
            }
            let water = level_at(c, p);
            if d < 0.0 {
                return water - (-d * 0.28).min(DEEP);
            }
            // Behind the bank the land may be lower than the water, and the bank slopes down to it.
            let bank = h + (water + DRY - h).max(0.0) * (1.0 - smooth(((d - 4.0) / (NEAR - 4.0)).clamp(0.0, 1.0)));
            let t = if road[c] && d > 0.0 { 1.0 } else { (d / BANK).min(1.0) };
            water + (bank - water) * (1.0 - (1.0 - t) * (1.0 - t))
        };

        let (mut height, mut water) = (Vec::with_capacity(side * side), Vec::with_capacity(side * side));
        for j in 0..side {
            for i in 0..side {
                let c = j * FINE * sheet.side + i * FINE;
                let p = sheet.spot(i * FINE, j * FINE);
                height.push(ground(c, p));
                water.push((off[c] < 0.0).then(|| level_at(c, p)));
            }
        }

        let cells = side - 1;
        let mut which = vec![None; cells * cells];
        let mut shores = Vec::new();
        for j in 0..cells {
            for i in 0..cells {
                let corners = || (0..CORNERS).map(|k| (i * FINE + k % (FINE + 1), j * FINE + k / (FINE + 1)));
                if corners().all(|(x, y)| off[y * sheet.side + x].abs() >= NEAR) {
                    continue;
                }
                let mut s = Shore { height: [0.0; CORNERS], off: [0.0; CORNERS], level: [0.0; CORNERS] };
                for (k, (x, y)) in corners().enumerate() {
                    let (c, p) = (y * sheet.side + x, sheet.spot(x, y));
                    (s.height[k], s.off[k]) = (ground(c, p), off[c]);
                    s.level[k] = if off[c] == f32::MAX { f32::NAN } else { level_at(c, p) };
                }
                which[j * cells + i] = Some(shores.len() as u32);
                shores.push(s);
            }
        }
        let mut t = Terrain { half, side, height, water, which, shores };
        t.close();
        t
    }

    /// A side that a finely cut square shares with a big one is straight, or there would be cracks.
    fn close(&mut self) {
        let cells = self.side - 1;
        let n = FINE + 1;
        for j in 0..cells {
            for i in 0..cells {
                let Some(k) = self.which[j * cells + i] else { continue };
                let other = |di: isize, dj: isize| {
                    let (x, y) = (i as isize + di, j as isize + dj);
                    x < 0 || y < 0 || x >= cells as isize || y >= cells as isize || self.which[y as usize * cells + x as usize].is_none()
                };
                let sides = [(other(0, -1), 0, 1), (other(0, 1), n * FINE, 1), (other(-1, 0), 0, n), (other(1, 0), FINE, n)];
                let h = &mut self.shores[k as usize].height;
                for (_, start, step) in sides.into_iter().filter(|s| s.0) {
                    let (a, b) = (h[start], h[start + FINE * step]);
                    for m in 1..FINE {
                        h[start + m * step] = a + (b - a) * m as f32 / FINE as f32;
                    }
                }
            }
        }
    }

    /// The big square a point is in, and how far along it is each way.
    fn cell(&self, p: Point) -> (usize, usize, f32, f32) {
        let n = self.side as f32 - 1.001;
        let (x, y) = (((p[0] + self.half) / STEP).clamp(0.0, n), ((p[1] + self.half) / STEP).clamp(0.0, n));
        (x as usize, y as usize, x.fract(), y.fract())
    }

    /// The small square within a finely cut one: its south-west corner, and how far along.
    fn small(a: f32, b: f32) -> (usize, f32, f32) {
        let (x, y) = ((a * FINE as f32).min(FINE as f32 - 0.001), (b * FINE as f32).min(FINE as f32 - 0.001));
        (y as usize * (FINE + 1) + x as usize, x.fract(), y.fract())
    }

    /// Height of the drawn ground, which is made of flat triangles.
    pub fn surface(&self, p: Point) -> f32 {
        let (i, j, a, b) = self.cell(p);
        if let Some(k) = self.which[j * (self.side - 1) + i] {
            let (c, a, b) = Terrain::small(a, b);
            let h = &self.shores[k as usize].height;
            return slant(a, b, [h[c], h[c + 1], h[c + FINE + 1], h[c + FINE + 2]]);
        }
        let h = |di: usize, dj: usize| self.height[(j + dj) * self.side + i + di];
        slant(a, b, [h(0, 0), h(1, 0), h(0, 1), h(1, 1)])
    }

    /// The height of the water at a point, if there is any.
    pub fn water(&self, p: Point) -> Option<f32> {
        if p[0].abs() > self.half || p[1].abs() > self.half {
            return None;
        }
        let (i, j, a, b) = self.cell(p);
        let Some(k) = self.which[j * (self.side - 1) + i] else { return self.water[j * self.side + i] };
        let s = &self.shores[k as usize];
        let (c, a, b) = Terrain::small(a, b);
        let d = [c, c + 1, c + FINE + 1, c + FINE + 2].map(|c| s.off[c]);
        (slant(a, b, d) < 0.0).then(|| s.level[(0..4).map(|k| [c, c + 1, c + FINE + 1, c + FINE + 2][k]).min_by(|&a, &b| s.off[a].total_cmp(&s.off[b])).unwrap()])
    }

    /// The ground in the color of whatever grows there, and all the water in it.
    pub fn draw(&self, kit: &mut Kit, color: impl Fn(Point) -> Tint) {
        let (n, cells) = (self.side, self.side - 1);
        let spot = |i: usize, j: usize| [i as f32 * STEP - self.half, j as f32 * STEP - self.half];
        let shape = kit.of(Mat::Land);
        let ids: Vec<u32> = (0..n * n).map(|k| shape.vertex(at(spot(k % n, k / n), self.height[k]), self.lean(spot(k % n, k / n)), Mat::Land.ground(), color(spot(k % n, k / n)))).collect();
        for j in 0..cells {
            for i in 0..cells {
                let Some(k) = self.which[j * cells + i] else {
                    let a = j * n + i;
                    shape.triangle(ids[a], ids[a + 1], ids[a + n + 1]);
                    shape.triangle(ids[a], ids[a + n + 1], ids[a + n]);
                    continue;
                };
                let s = &self.shores[k as usize];
                let from = spot(i, j);
                let fine: Vec<u32> = (0..CORNERS).map(|c| {
                    let p = [from[0] + (c % (FINE + 1)) as f32 * SMALL, from[1] + (c / (FINE + 1)) as f32 * SMALL];
                    // Bare earth at the water's edge.
                    let bare = (1.0 - (s.off[c] - 0.6) / 2.6).clamp(0.0, 1.0);
                    shape.vertex(at(p, s.height[c]), self.lean(p), Mat::Land.ground(), mix(color(p), MUD, 0.8 * bare))
                }).collect();
                for y in 0..FINE {
                    for x in 0..FINE {
                        let a = y * (FINE + 1) + x;
                        shape.triangle(fine[a], fine[a + 1], fine[a + FINE + 2]);
                        shape.triangle(fine[a], fine[a + FINE + 2], fine[a + FINE + 1]);
                    }
                }
            }
        }

        // One sheet of water, which goes on a little way under the banks.
        let shape = kit.of(Mat::Water);
        for j in 0..cells {
            for i in 0..cells {
                let from = spot(i, j);
                let Some(k) = self.which[j * cells + i] else {
                    let corners = [(0, 0), (1, 0), (1, 1), (0, 1)];
                    let level = corners.map(|(x, y)| self.water[(j + y) * n + i + x]);
                    if let [Some(a), Some(b), Some(c), Some(d)] = level {
                        // Wide enough to leave no gap beside finer squares.
                        let ids: Vec<u32> = corners.iter().zip([a, b, c, d]).map(|(&(x, y), h)| shape.vertex(at([from[0] + x as f32 * (STEP + 0.1) - 0.05, from[1] + y as f32 * (STEP + 0.1) - 0.05], h), Vec3::Y, Mat::Water.ground(), MIDDLE)).collect();
                        shape.triangle(ids[0], ids[1], ids[2]);
                        shape.triangle(ids[0], ids[2], ids[3]);
                    }
                    continue;
                };
                let s = &self.shores[k as usize];
                let mut ids = [None; CORNERS];
                for y in 0..FINE {
                    for x in 0..FINE {
                        let a = y * (FINE + 1) + x;
                        let quad = [a, a + 1, a + FINE + 2, a + FINE + 1];
                        if quad.iter().all(|&c| s.off[c] >= 0.0) {
                            continue;
                        }
                        let v = quad.map(|c| *ids[c].get_or_insert_with(|| {
                            let p = [from[0] + (c % (FINE + 1)) as f32 * SMALL, from[1] + (c / (FINE + 1)) as f32 * SMALL];
                            let deep = (-s.off[c] / 11.0).clamp(0.0, 1.0);
                            shape.vertex(at(p, s.level[c]), Vec3::Y, Mat::Water.ground(), mix(SHALLOW, MIDDLE, deep * (2.0 - deep)))
                        }));
                        shape.triangle(v[0], v[1], v[2]);
                        shape.triangle(v[0], v[2], v[3]);
                    }
                }
            }
        }
        self.beyond(kit, color);
        // A place may have no water at all.
        kit.shapes.retain(|_, s| !s.is_empty());
    }

    /// Which way the ground faces, so that slopes catch the light.
    fn lean(&self, p: Point) -> Vec3 {
        let h = |x: f32, y: f32| self.surface([p[0] + x, p[1] + y]);
        Vec3::new(h(-4.0, 0.0) - h(4.0, 0.0), 8.0, h(0.0, 4.0) - h(0.0, -4.0)).normalize()
    }

    /// The country beyond the map. It starts as high as the edge and evens out. Rivers go on for a while
    /// and close up, and wide water goes on to the horizon.
    fn beyond(&self, kit: &mut Kit, color: impl Fn(Point) -> Tint) {
        const OUT: [f32; 6] = [1.0, 1.08, 1.22, 1.5, 2.2, 10.0];
        let last = self.side - 1;
        // Counter-clockwise around the edge, from the south-west corner.
        let around: Vec<(usize, usize)> = (0..last).map(|k| (k, 0)).chain((0..last).map(|k| (last, k))).chain((0..last).map(|k| (last - k, last))).chain((0..last).map(|k| (0, last - k))).collect();
        let n = around.len();
        let spot = |k: usize| [around[k % n].0 as f32 * STEP - self.half, around[k % n].1 as f32 * STEP - self.half];
        let of = |k: usize| around[k % n].1 * self.side + around[k % n].0;
        let dry: Vec<f32> = (0..n).filter(|&k| self.water[of(k)].is_none()).map(|k| self.height[of(k)]).collect();
        let even = if dry.is_empty() { 0.0 } else { dry.iter().sum::<f32>() / dry.len() as f32 };
        let land = |k: usize, ring: usize| {
            let t = (ring as f32 / 3.0).min(1.0);
            let h = self.height[of(k)];
            // Below the water as far as it goes.
            if self.water[of(k)].is_some() && ring < 4 { h } else { h + (even - h) * smooth(t) }
        };
        let sea: Vec<bool> = self.wide_water(&around);
        let shape = kit.of(Mat::Land);
        let mut rows: Vec<Vec<u32>> = Vec::new();
        for (ring, out) in OUT.iter().enumerate() {
            rows.push((0..=n).map(|k| {
                let p = spot(k);
                let h = if sea[k % n] { self.height[of(k)] } else { land(k, ring) };
                shape.vertex(at(p.map(|v| v * out), h), Vec3::Y, Mat::Land.ground(), mix(color(p), FOREST, (ring as f32 / 2.0).min(1.0)))
            }).collect());
        }
        for r in rows.windows(2) {
            for k in 0..n {
                shape.triangle(r[0][k], r[1][k], r[1][k + 1]);
                shape.triangle(r[0][k], r[1][k + 1], r[0][k + 1]);
            }
        }
        let shape = kit.of(Mat::Water);
        // From a dry place on, so that no water is cut in two where the count begins. Where there is
        // none, the water goes all the way around and ends where it began.
        let start = (0..n).find(|&k| self.water[of(k)].is_none());
        let end = start.map_or(n + 1, |s| s + n);
        let mut k = start.unwrap_or(0);
        while k < end {
            let long = (k..end).take_while(|&k| self.water[of(k)].is_some()).count();
            if long < 2 {
                k += 1;
                continue;
            }
            let middle = spot(k + long / 2);
            let wide = sea[k % n];
            let ends: &[f32] = if wide { &OUT } else { &OUT[..4] };
            let mut before: Vec<u32> = Vec::new();
            for (ring, out) in ends.iter().enumerate() {
                let narrow = if wide { 0.0 } else { (ring as f32 / 3.0).powi(2) };
                let row: Vec<u32> = (k..k + long).map(|k| {
                    let p = spot(k);
                    let q = std::array::from_fn(|c| (p[c] + narrow * (middle[c] - p[c])) * out);
                    shape.vertex(at(q, self.water[of(k)].unwrap_or(RIVER)), Vec3::Y, Mat::Water.ground(), MIDDLE)
                }).collect();
                for m in 1..before.len() {
                    shape.triangle(before[m - 1], row[m - 1], row[m]);
                    shape.triangle(before[m - 1], row[m], before[m]);
                }
                before = row;
            }
            k += long;
        }
    }

    /// Where along the edge of the map there is a sea or a big lake, and not a river.
    fn wide_water(&self, around: &[(usize, usize)]) -> Vec<bool> {
        let wet: Vec<bool> = around.iter().map(|&(i, j)| self.water[j * self.side + i].is_some()).collect();
        let n = wet.len();
        let mut out = vec![false; n];
        for k in 0..n {
            let run = |step: usize| (1..n).take_while(|m| wet[(k + m * step) % n]).count();
            out[k] = wet[k] && run(1) + run(n - 1) >= 40;
        }
        out
    }

    /// The top of a small body of water that is dug on a building site, with grass sloping down around it.
    pub fn pond(&self, kit: &mut Kit, ring: &[Point], up: f32) {
        let c = life_towers::site::map::middle(ring);
        let out = |p: Point, m: f32| {
            let far = (p[0] - c[0]).hypot(p[1] - c[1]).max(0.1);
            [p[0] + (p[0] - c[0]) / far * m, p[1] + (p[1] - c[1]) / far * m]
        };
        let level = ring.iter().map(|&p| self.surface(p)).fold(f32::MIN, f32::max) + up;
        kit.level(Mat::Water, &ring.iter().map(|&p| at(p, level)).collect::<Vec<_>>(), [1.0; 3], true);
        for (k, &p) in ring.iter().enumerate() {
            let q = ring[(k + 1) % ring.len()];
            let (a, b) = (out(p, 2.2), out(q, 2.2));
            let low = |p: Point| at(p, self.surface(p) - 0.1);
            let bank = [at(p, level + 0.12), low(a), low(b), at(q, level + 0.12)];
            let shape = kit.of(Mat::Land);
            let ids = bank.map(|v| shape.vertex(v, Vec3::Y, Mat::Land.ground(), super::scene::COUNTRY));
            // Whichever way around the outline goes, the grass faces up.
            for t in [[0, 1, 2], [0, 2, 3]] {
                let [u, v, w] = t.map(|k: usize| bank[k]);
                let up = (v - u).cross(w - u).y > 0.0;
                let [u, v, w] = t.map(|k| ids[k]);
                if up { shape.triangle(u, v, w) } else { shape.triangle(u, w, v) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use life_towers::site::map::{Ground, Road, Stream};

    /// A hillside that falls 60 metres to the south, with a lot in the middle.
    fn hill() -> SiteMap {
        let cells = 100;
        let height = (0..cells * cells).map(|k| 30.0 - 60.0 * (k / cells) as f32 / cells as f32).collect();
        serde_json::from_value(serde_json::json!({
            "half": 500.0, "near": 500.0, "plot": [[-35.0, -50.0], [35.0, -50.0], [35.0, 50.0], [-35.0, 50.0]], "buildings": [], "roads": [], "water": [], "places": [], "trees": [],
            "ground": Ground { step: 10.0, cells, height }, "water_in_ground": true
        })).unwrap()
    }

    fn water_triangles(t: &Terrain) -> Vec<[Vec3; 3]> {
        let mut kit = Kit::default();
        t.draw(&mut kit, |_| [0.5; 3]);
        assert!(kit.shapes[&Mat::Land].triangles().all(|[a, b, c]| (b - a).cross(c - a).y > 0.0), "the ground faces up");
        kit.shapes.get(&Mat::Water).into_iter().flat_map(|s| s.triangles()).collect()
    }

    /// Around every shore of the real maps: the ground is above the water on one side and below it on the
    /// other, and there is only one sheet of water in any place.
    #[test]
    fn the_ground_decides_where_water_ends() {
        for place in ["deep-creek", "auckland-new-lynn"] {
            let map = SiteMap::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sites")).join(place).as_ref()).unwrap();
            let t = Terrain::new(&map, false);
            let (mut shores, mut wrong) = (0, 0);
            for (k, ring) in map.water.iter().enumerate() {
                let level = map.water_level.get(k).copied().unwrap_or(RIVER);
                for w in ring.windows(2) {
                    let long = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                    let (x, y) = ((w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0);
                    let out = [(w[1][1] - w[0][1]) / long * 3.0, (w[0][0] - w[1][0]) / long * 3.0];
                    let (dry, wet) = ([x + out[0], y + out[1]], [x - out[0], y - out[1]]);
                    let inside_any = |p: Point| map.water.iter().any(|r| inside(p, r));
                    if long < 6.0 || x.abs().max(y.abs()) > map.half - 10.0 || inside_any(dry) || !inside_any(wet) {
                        continue;
                    }
                    shores += 1;
                    wrong += (t.surface(dry) <= level || t.surface(wet) >= level || t.water(dry).is_some() || t.water(wet) != Some(level)) as u32;
                }
            }
            // A corner narrower than the squares may be cut off.
            assert!(shores > 40 && wrong * 30 <= shores, "{place}: {wrong} of {shores}");
            let mut seen = std::collections::BTreeMap::new();
            for [a, b, c] in water_triangles(&t) {
                let m = (a + b + c) / 3.0;
                if m.x.abs().max(m.z.abs()) < map.half {
                    *seen.entry(((m.x * 4.0).round() as i32, (m.z * 4.0).round() as i32)).or_insert(0) += 1;
                }
            }
            assert!(seen.values().all(|&n| n == 1), "{place}: water on top of water");
        }
    }

    /// Where finely cut squares end, both sides are equally high.
    #[test]
    fn the_ground_has_no_cracks() {
        let mut map = hill();
        map.water.push(vec![[-300.0, -210.0], [200.0, -190.0], [230.0, -140.0], [-280.0, -170.0]]);
        map.streams.push(Stream { line: vec![[-400.0, 480.0], [120.0, 100.0], [140.0, -480.0]], wide: 4.0 });
        let t = Terrain::new(&map, true);
        for i in 1..99 {
            for k in 0..200 {
                let (line, along) = (i as f32 * STEP - 500.0, k as f32 * 5.0 - 499.0);
                for (p, q) in [([line - 1e-3, along], [line + 1e-3, along]), ([along, line - 1e-3], [along, line + 1e-3])] {
                    assert!((t.surface(p) - t.surface(q)).abs() < 0.02, "{p:?}");
                }
            }
        }
    }

    #[test]
    fn a_stream_runs_downhill_and_under_the_road() {
        let mut map = hill();
        map.streams.push(Stream { line: vec![[200.0, 450.0], [200.0, -450.0]], wide: 4.0 });
        map.roads.push(Road { line: vec![[0.0, 200.0], [400.0, 200.0]], kind: "residential".into(), name: None, lanes: None });
        let t = Terrain::new(&map, true);
        let levels: Vec<f32> = (-4..=4).map(|k| t.water([200.0, k as f32 * 100.0 + 50.0]).unwrap_or(f32::NAN)).take(8).collect();
        assert!(levels.windows(2).all(|w| w[1] > w[0] + 3.0), "{levels:?}");
        assert!(t.water([200.0, 200.0]).is_none() && t.water([200.0, 180.0]).is_some());
        assert!(!water_triangles(&t).is_empty());
    }

    /// A sea that the map cuts off goes on to the horizon.
    #[test]
    fn the_sea_does_not_end_with_the_map() {
        let mut map = hill();
        map.ground.height.iter_mut().enumerate().for_each(|(k, h)| *h = if k / 100 < 30 { -12.0 } else { 0.0 });
        map.water.push(vec![[-500.0, 200.0], [500.0, 200.0], [500.0, 500.0], [-500.0, 500.0]]);
        let t = Terrain::new(&map, true);
        assert!((0..100).all(|k| t.water([k as f32 * 10.0 - 499.0, 499.9]) == Some(-12.0)));
        let far = water_triangles(&t).iter().flatten().map(|p| -p.z).fold(0.0, f32::max);
        assert!(far > 4000.0, "{far}");
        assert!(water_triangles(&t).iter().flatten().all(|p| p.y == -12.0));
    }

    /// The corner where the count around the map begins is no gap in the sea.
    #[test]
    fn the_sea_goes_around_every_corner() {
        for all in [false, true] {
            let mut map = hill();
            map.ground.height.iter_mut().for_each(|h| *h = -12.0);
            map.water.push(if all { vec![[-500.0, -500.0], [500.0, -500.0], [500.0, 500.0], [-500.0, 500.0]] } else { vec![[-500.0, -500.0], [500.0, -500.0], [500.0, -200.0], [-200.0, -200.0], [-200.0, 500.0], [-500.0, 500.0]] });
            let t = Terrain::new(&map, false);
            let sea = water_triangles(&t);
            for k in 0..200 {
                // On a line that cuts the south-west corner off.
                let s = k as f32 / 199.0;
                let p = [-900.0 + 890.0 * s, -10.0 - 890.0 * s];
                let on = |[a, b, c]: &[Vec3; 3]| {
                    let cross = |a: &Vec3, b: &Vec3| (b.x - a.x) * (-p[1] - a.z) - (b.z - a.z) * (p[0] - a.x);
                    let (u, v, w) = (cross(a, b), cross(b, c), cross(c, a));
                    u.min(v).min(w) >= -0.01 || u.max(v).max(w) <= 0.01
                };
                assert!(sea.iter().any(on), "{all} {p:?}");
            }
        }
    }

    /// A ditch narrower than the squares is one ditch and not a row of puddles.
    #[test]
    fn a_narrow_ditch_holds_together() {
        for (y, tilt) in [(200.2, 0.0), (200.2, 9.0), (201.1, 31.0)] {
            let mut map = hill();
            map.water.push(vec![[-300.0, y], [300.0, y + tilt], [300.0, y + tilt + 1.6], [-300.0, y + 1.6]]);
            let t = Terrain::new(&map, false);
            for k in 0..590 {
                let x = k as f32 - 295.0;
                assert!(t.water([x, y + 0.8 + tilt * (x + 300.0) / 600.0]).is_some(), "{y} {tilt} {x}");
            }
        }
    }

    /// Uphill of a lot that was dug out, a stream comes down with the land and stands on no wall.
    #[test]
    fn a_stream_beside_a_lot_stands_on_no_wall() {
        for north in [60.0, -60.0] {
            let mut map = hill();
            map.ground.height.iter_mut().for_each(|h| *h *= 1.6);
            map.streams.push(Stream { line: vec![[-300.0, north], [300.0, north]], wide: 5.0 });
            let t = Terrain::new(&map, true);
            assert!(t.water([0.0, north]).is_some());
            for k in -45..45 {
                for x in [-30.0, 0.0, 200.0] {
                    let (a, b) = (t.surface([x, k as f32 * SMALL]), t.surface([x, (k + 1) as f32 * SMALL]));
                    assert!((a - b).abs() < 2.0, "{north}: from {a} to {b} at {x}, {k}");
                }
            }
        }
    }

    #[test]
    fn a_lot_on_a_hill_is_made_nearly_level() {
        let t = Terrain::new(&hill(), true);
        let (low, high) = (t.surface([0.0, -45.0]), t.surface([0.0, 45.0]));
        assert!((high - low - 90.0 * STEEP).abs() < 0.3, "{low} {high}");
        assert!(t.surface([0.0, 100.0]) - t.surface([0.0, -100.0]) > 11.0, "the hill around it stays");
    }
}
