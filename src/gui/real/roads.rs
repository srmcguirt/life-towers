//! The streets around: where cars can go, and what is painted on them and stands beside them.

use std::collections::BTreeMap;

use bevy::prelude::*;
use life_towers::site::layout::along;
use life_towers::site::map::{Lot, Point, Road, inside};

use super::kit::{Kit, Mat, Tint, at};
use super::scene::{CONCRETE, COUNTRY, Land, ROAD};

/// Roads within this distance of the middle have their markings painted.
const PAINTED: f32 = 900.0;
/// How many points before a bridge a road begins to climb.
const CLIMB: usize = 5;
/// A road this far above the ground is on a bridge, or on the ramp to one.
const RAISED: f32 = 0.5;
/// Two points of one road are different places when it is at least this far from one to the other.
const APART: f32 = 4.0;
const WHITE: Tint = [0.90, 0.88, 0.84];
const YELLOW: Tint = [0.94, 0.76, 0.38];
const WOOD: Tint = [0.44, 0.33, 0.29];

/// A road that cars use.
#[derive(Default)]
pub struct Drive {
    /// Which of the roads on the map it is.
    pub road: usize,
    pub line: Vec<Vec3>,
    /// Which of its points are on a bridge. A ramp that leads up to one is not.
    pub over: Vec<bool>,
    /// How far along every point is, in metres.
    pub far: Vec<f32>,
    pub main: bool,
    /// Points where another road joins.
    pub corners: Vec<usize>,
    /// The road that goes straight on from its first point, and from its last one: which, the point
    /// on it, and whether to follow it from its end to its beginning.
    pub on: [Option<(usize, usize, bool)>; 2],
}

/// Which roads meet where, by place in half metres: road and point on it.
pub type Joins = BTreeMap<(i32, i32), Vec<(usize, usize)>>;

fn key(p: Vec3) -> (i32, i32) {
    ((2.0 * p.x).round() as i32, (2.0 * p.z).round() as i32)
}

/// How far along a road each of its points is.
fn along_it(line: &[Vec3]) -> Vec<f32> {
    let mut far = vec![0.0];
    far.extend(line.windows(2).scan(0.0, |sum, w| { *sum += w[0].distance(w[1]); Some(*sum) }));
    far
}

/// Find out which roads meet. A road can also meet itself, as one that goes around in a ring does.
pub fn join(mut drives: Vec<Drive>) -> (Vec<Drive>, Joins) {
    let mut joins = Joins::new();
    for (r, d) in drives.iter_mut().enumerate() {
        d.far = along_it(&d.line);
        for (k, &p) in d.line.iter().enumerate() {
            joins.entry(key(p)).or_default().push((r, k));
        }
    }
    joins.retain(|_, v| v.iter().any(|j| j.0 != v[0].0 || drives[j.0].far[j.1] - drives[j.0].far[v[0].1] > APART));
    // Where they meet they are as high as the highest of them, and the others climb up to it. That may
    // lift the next corner too, so a few times over.
    for _ in 0..4 {
        let tops: BTreeMap<(i32, i32), f32> = joins.iter().map(|(&at, v)| (at, v.iter().map(|&(r, k)| drives[r].line[k].y).fold(f32::MIN, f32::max))).collect();
        for Drive { line, .. } in &mut drives {
            let lift: Vec<f32> = line.iter().map(|&p| tops.get(&key(p)).map_or(0.0, |top| top - p.y)).collect();
            for (k, p) in line.iter_mut().enumerate() {
                let from = k.saturating_sub(CLIMB);
                p.y += lift[from..].iter().take(k + CLIMB + 1 - from).enumerate().map(|(i, up)| up * (1.0 - (from + i).abs_diff(k) as f32 / (CLIMB + 1) as f32)).fold(0.0, f32::max);
            }
        }
    }
    for d in &mut drives {
        d.far = along_it(&d.line);
        d.corners = (0..d.line.len()).filter(|&k| joins.contains_key(&key(d.line[k]))).collect();
    }
    for r in 0..drives.len() {
        let line = &drives[r].line;
        let last = line.len() - 1;
        let way = |a: Vec3, b: Vec3| ((b - a) * Vec3::new(1.0, 0.0, 1.0)).normalize_or_zero();
        let on = [(0, 1), (last, last - 1)].map(|(end, before)| {
            let ahead = way(line[before], line[end]);
            let to = |&(r, k, back): &(usize, usize, bool)| { let l = &drives[r].line; way(l[k], l[if back { k - 1 } else { k + 1 }]).dot(ahead) };
            ways(&drives, &joins, r, end).max_by(|a, b| to(a).total_cmp(&to(b))).filter(|w| to(w) > 0.9)
        });
        drives[r].on = on;
    }
    (drives, joins)
}

/// The ways on from a point of a road: another road or another part of this one, the point on it,
/// and whether to follow it from its end to its beginning.
fn ways<'a>(drives: &'a [Drive], joins: &'a Joins, road: usize, k: usize) -> impl Iterator<Item = (usize, usize, bool)> + 'a {
    let here = joins.get(&key(drives[road].line[k])).map_or(&[][..], |v| v);
    let far = move |k: usize| drives[road].far[k];
    here.iter().filter(move |j| j.0 != road || (far(j.1) - far(k)).abs() > APART).flat_map(|&(r, k)| {
        let last = drives[r].line.len() - 1;
        [(k > 0).then_some((r, k, true)), (k < last).then_some((r, k, false))].into_iter().flatten()
    })
}

/// A road with what it takes to lay paint on it: how wide and how high it is, and its bridges and
/// ramps.
struct Bed<'a> {
    line: &'a [Point],
    wide: f32,
    up: f32,
    decks: Vec<[Vec3; 2]>,
}

impl Bed<'_> {
    /// The height of the bridge or ramp here, if there is one.
    fn deck(&self, p: Point) -> Option<f32> {
        self.decks.iter().filter_map(|[a, b]| {
            let (dx, dy) = (b.x - a.x, a.z - b.z);
            let (ex, ey) = (p[0] - a.x, p[1] + a.z);
            let long = dx.hypot(dy).max(1e-3);
            let (t, side) = ((ex * dx + ey * dy) / long / long, (ey * dx - ex * dy) / long);
            ((-0.01..=1.01).contains(&t) && side.abs() <= self.wide / 2.0).then_some(a.y + t * (b.y - a.y))
        }).reduce(f32::max)
    }
}

pub fn is_main(kind: &str) -> bool {
    matches!(kind, "trunk" | "primary" | "secondary" | "tertiary")
}

impl Land {
    /// The ways on from a point of a road.
    pub fn ways(&self, road: usize, k: usize) -> impl Iterator<Item = (usize, usize, bool)> + '_ {
        ways(&self.drives, &self.joins, road, k)
    }

    /// Is this piece of a road above the ground?
    fn raised(&self, w: &[Vec3]) -> bool {
        w.iter().any(|p| p.y - self.surface([p.x, -p.z]) >= RAISED)
    }

    /// The bridges on a road, and the ramps that lead up to them.
    pub fn bridge(&self, kit: &mut Kit, d: &Drive) {
        let wide = if d.main { 13.0 } else { 7.5 };
        for (k, w) in d.line.windows(2).enumerate().filter(|(_, w)| self.raised(w)) {
            let (a, b) = (w[0], w[1]);
            let side = (b - a).cross(Vec3::Y).normalize_or_zero() * wide / 2.0;
            if d.over[k] || d.over[k + 1] {
                let (down, up) = (Vec3::Y * 0.7, Vec3::Y * 0.9);
                kit.level(Mat::Asphalt, &[a + side, b + side, b - side, a - side], [0.50, 0.50, 0.50], true);
                for s in [side, -side] {
                    let q = [a + s - down, b + s - down, b + s + up, a + s + up];
                    kit.quad(Mat::Plain, q, CONCRETE);
                    kit.quad(Mat::Plain, [q[1], q[0], q[3], q[2]], CONCRETE);
                }
                continue;
            }
            // A ramp is a bank of earth with the road on top. Other roads run up the bank, so there is
            // nothing at its sides that would shut them out.
            kit.level(Mat::Plain, &[a + side, b + side, b - side, a - side], ROAD, true);
            let n = (a.distance(b) / 2.0).ceil().max(1.0);
            for s in [side, -side] {
                let edge = |i: f32| a.lerp(b, i / n) + s;
                let foot = |i: f32| {
                    let top = edge(i);
                    let high = (top.y - self.surface([top.x, -top.z])).max(0.0);
                    let out = top + s.normalize_or_zero() * (2.0 * high + 0.2);
                    let p = [out.x, -out.z];
                    at(p, self.surface(p) - 0.05)
                };
                for i in 0..n as usize {
                    let i = i as f32;
                    let ring = [edge(i), edge(i + 1.0), foot(i + 1.0), foot(i)];
                    let middle = (ring[2] + ring[3]) / 2.0;
                    let p = [middle.x, -middle.z];
                    let road = self.map.roads.iter().any(|r| self.drawn(r).is_some_and(|(wide, _)| wide > 4.0 && along(p, &r.line) < wide / 2.0));
                    let (m, tint) = if road { (Mat::Plain, ROAD) } else { (Mat::Land, COUNTRY) };
                    kit.level(m, &ring, tint, true);
                }
            }
        }
    }

    /// Lines on the roads, at the widths they are drawn with, and what stands beside them.
    pub fn street_life(&self, kit: &mut Kit) {
        let near = |r: &&Road| r.line.iter().any(|p| p[0].hypot(p[1]) < PAINTED);
        let roads: Vec<(&Road, f32, f32)> = self.map.roads.iter().filter(near).filter_map(|r| self.drawn(r).map(|(wide, up)| (r, wide, up))).filter(|r| r.1 > 5.0).collect();
        // Yellow between the directions where cars keep right, white where they keep left.
        let split = if self.map.drive_left { WHITE } else { YELLOW };
        for (n, &(r, wide, up)) in roads.iter().enumerate() {
            let others: Vec<&(&Road, f32, f32)> = roads.iter().enumerate().filter(|(k, o)| *k != n && meet(&o.0.line, &r.line, 14.0)).map(|(_, o)| o).collect();
            // The map cuts long roads into pieces. The next piece is no corner, so the paint runs on.
            let same = |p: Point, q: Point| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.5;
            let runs_on = |o: &(&Road, f32, f32)| {
                let end = [r.line.first(), r.line.last()].into_iter().flatten().find(|&&p| [o.0.line.first(), o.0.line.last()].into_iter().flatten().any(|&q| same(p, q)));
                is_main(&o.0.kind) && end.is_some_and(|&p| !others.iter().any(|x| !std::ptr::eq(x.0, o.0) && along(p, &x.0.line) < 1.0))
            };
            let crossing: Vec<&(&Road, f32, f32)> = others.iter().copied().filter(|o| !runs_on(o)).collect();
            let open = |p: Point, more: f32| !crossing.iter().any(|o| along(p, &o.0.line) < o.1 / 2.0 + more);
            let decks = self.drives.iter().filter(|d| std::ptr::eq(&self.map.roads[d.road], r)).flat_map(|d| d.line.windows(2)).filter(|w| self.raised(w)).map(|w| [w[0], w[1]]).collect();
            let bed = Bed { line: &r.line, wide, up, decks };
            if is_main(&r.kind) {
                self.stripe(kit, &bed, 0.0, [1.0, 0.0], 0.34, split, |p| open(p, 0.5));
                if wide > 12.0 {
                    for side in [-1.0, 1.0] {
                        self.stripe(kit, &bed, side * wide / 4.0, [3.2, 6.4], 0.24, WHITE, |p| open(p, 1.0));
                        self.stripe(kit, &bed, side * (wide / 2.0 - 0.4), [1.0, 0.0], 0.20, WHITE, |p| open(p, 1.0));
                    }
                }
            }
            // Where a side street ends at a main road, cars stop at a line.
            for (end, next) in [(0, 1), (r.line.len() - 1, r.line.len().saturating_sub(2))] {
                let (p, q) = (r.line[end], r.line[next]);
                let long = (q[0] - p[0]).hypot(q[1] - p[1]);
                let Some(main) = others.iter().find(|o| is_main(&o.0.kind) && !is_main(&r.kind) && along(p, &o.0.line) < 1.0) else { continue };
                let back = main.1 / 2.0 + 1.6;
                if long < back + 1.0 {
                    continue;
                }
                let road = Lot { at: p, long: 0.0, deep: 0.0, turn: (q[1] - p[1]).atan2(q[0] - p[0]).to_degrees() };
                // Their own half of the road, for somebody driving toward the corner.
                let side = if self.map.drive_left { -1.0 } else { 1.0 } * wide / 4.0;
                let bar = Lot { at: road.point(back, side), long: 0.55, deep: wide / 2.0 - 0.7, ..road };
                if self.firm(&bed, &[p, q], bar.at) {
                    self.paint(kit, &bar, &bed, WHITE);
                }
            }
        }
        // Paths that are really there. Around a lot they are part of the field.
        for r in self.map.roads.iter().filter(|_| !self.has_lot()).filter(near).filter(|r| matches!(r.kind.as_str(), "footway" | "path" | "pedestrian" | "cycleway" | "sidewalk")) {
            for w in r.line.windows(2) {
                let mid = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
                if [w[0], w[1], mid].iter().all(|&p| dry_land(self, p)) {
                    self.strip(kit, Mat::Paving, w, 1.8, 0.29, CONCRETE);
                }
            }
        }
        self.poles(kit, &roads);
    }

    /// Is there a road to paint at this point of this piece of it?
    fn firm(&self, bed: &Bed, piece: &[Point], p: Point) -> bool {
        let edge = self.map.half - 8.0;
        p[0].abs() < edge && p[1].abs() < edge && (bed.deck(p).is_some() || self.shown(piece) && !self.wet(p))
    }

    /// A line of paint along a road, `side` metres to the left of its middle: `on` metres of it, then
    /// `off` metres of nothing, wherever `open` allows.
    #[allow(clippy::too_many_arguments)]
    fn stripe(&self, kit: &mut Kit, bed: &Bed, side: f32, [on, off]: [f32; 2], wide: f32, tint: Tint, open: impl Fn(Point) -> bool) {
        let solid = off == 0.0;
        let mut gone = 0.0;
        for w in bed.line.windows(2) {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let long = dx.hypot(dy);
            let l = Lot { at: w[0], long: 0.0, deep: wide, turn: dy.atan2(dx).to_degrees() };
            // Half as long as the pieces of the road itself, so that it bends where the road does.
            let step = if solid { long.max(0.01) / (long / 5.0).ceil().max(1.0) / 2.0 } else { on + off };
            let mut t = if solid { 0.0 } else { (step - gone % step) % step };
            while t < long {
                let to = if solid { (t + step).min(long) } else { t + on };
                let piece = Lot { at: l.point((t + to) / 2.0, side), long: to - t, ..l };
                if to <= long + 0.01 && self.firm(bed, w, piece.at) && open(piece.at) {
                    self.paint(kit, &piece, bed, tint);
                }
                t += step;
            }
            gone += long;
        }
    }

    /// A bit of paint on a road.
    fn paint(&self, kit: &mut Kit, l: &Lot, bed: &Bed, tint: Tint) {
        let high = |u: f32, v: f32| {
            let p = l.point(u * l.long, v * l.deep);
            let ground = self.laid(p, bed.line, [bed.wide, bed.up]).unwrap_or_else(|| self.surface(p) + bed.up);
            bed.deck(p).map_or(ground, |deck| deck.max(ground))
        };
        let ends = [high(-0.5, 0.0), high(0.5, 0.0)];
        // Over a hump it lies as high as the hump.
        let more = (high(0.0, 0.0) - (ends[0] + ends[1]) / 2.0).max(0.0) + 0.04;
        let shape = kit.of(Mat::Plain);
        let v = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].map(|(u, v)| shape.vertex(at(l.point(u * l.long, v * l.deep), high(u, v) + more), Vec3::Y, Mat::Plain.ground(), tint));
        shape.triangle(v[0], v[1], v[2]);
        shape.triangle(v[0], v[2], v[3]);
    }

    /// The height of the road at a point on it, as `strip` lays it: flat pieces of up to five metres,
    /// and a round one at every corner.
    fn laid(&self, p: Point, road: &[Point], [wide, up]: [f32; 2]) -> Option<f32> {
        let mut top: Option<f32> = None;
        let mut under = |h: f32| top = Some(top.map_or(h, |t: f32| t.max(h)));
        for w in road.windows(2) {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let long = dx.hypot(dy);
            let (ex, ey) = (p[0] - w[0][0], p[1] - w[0][1]);
            let (u, v) = ((ex * dx + ey * dy) / long / long, (ey * dx - ex * dy) / long / wide + 0.5);
            if long > 0.0 && (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                let (n, k) = ((long / 5.0).ceil(), (wide / 5.0).ceil());
                let (i, j) = ((u * n).min(n - 0.001).floor(), (v * k).min(k - 0.001).floor());
                let (a, b) = (u * n - i, v * k - j);
                let h = |i: f32, j: f32| { let (s, t) = (i / n, (j / k - 0.5) * wide / long); self.surface([w[0][0] + dx * s - dy * t, w[0][1] + dy * s + dx * t]) };
                let (h0, h2) = (h(i, j), h(i + 1.0, j + 1.0));
                under(if a >= b { let h1 = h(i + 1.0, j); h0 + a * (h1 - h0) + b * (h2 - h1) } else { let h1 = h(i, j + 1.0); h0 + b * (h1 - h0) + a * (h2 - h1) });
            }
        }
        for c in road {
            let (dx, dy, r) = (p[0] - c[0], p[1] - c[1], wide / 2.0);
            if dx.hypot(dy) < r {
                let part = std::f32::consts::FRAC_PI_8;
                let k = (dy.atan2(dx) / part).floor();
                let rim = [k, k + 1.0].map(|k| { let (s, c_) = (k * part).sin_cos(); [c_ * r, s * r] });
                // How much of each corner of the slice is in this point.
                let all = rim[0][0] * rim[1][1] - rim[0][1] * rim[1][0];
                let (a, b) = ((dx * rim[1][1] - dy * rim[1][0]) / all, (rim[0][0] * dy - rim[0][1] * dx) / all);
                let h = rim.map(|q| self.surface([c[0] + q[0], c[1] + q[1]]));
                under(self.surface(*c) * (1.0 - a - b) + h[0] * a + h[1] * b);
            }
        }
        top.map(|t| t + up)
    }

    /// Wooden poles with wires, along one side of the biggest roads nearby.
    fn poles(&self, kit: &mut Kit, roads: &[(&Road, f32, f32)]) {
        const APART: f32 = 42.0;
        let mut placed: Vec<Point> = Vec::new();
        for (r, wide, _) in roads.iter().filter(|r| is_main(&r.0.kind)) {
            let mut last: Option<[Vec3; 2]> = None;
            let mut next = APART / 2.0;
            let mut gone = 0.0;
            for w in r.line.windows(2) {
                let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
                let long = dx.hypot(dy);
                let l = Lot { at: w[0], long: 0.0, deep: 0.0, turn: dy.atan2(dx).to_degrees() };
                while next < gone + long {
                    let p = l.point(next - gone, -(wide / 2.0 + 2.4));
                    next += APART;
                    let clear = p[0].hypot(p[1]) < 520.0
                        && dry_land(self, p)
                        && !roads.iter().any(|o| along(p, &o.0.line) < o.1 / 2.0 + 1.2)
                        && !self.map.buildings.iter().any(|b| (b.outline[0][0] - p[0]).abs() < 80.0 && inside(p, &b.outline))
                        && !placed.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 24.0);
                    if !clear {
                        last = None;
                        continue;
                    }
                    placed.push(p);
                    let y = self.surface(p);
                    let arm = |s: f32| at(Lot { at: p, ..l }.point(0.0, s), y + 8.6);
                    kit.small(|kit| {
                        kit.bar(Mat::Plain, at(p, y - 0.3), at(p, y + 9.4), 0.28, WOOD);
                        kit.bar(Mat::Plain, arm(-1.1), arm(1.1), 0.18, WOOD);
                        let ends = [arm(-0.95), arm(0.95)].map(|q| q + Vec3::Y * 0.15);
                        if let Some(was) = last.filter(|q| q[0].distance(ends[0]) < 1.6 * APART) {
                            // Wires hang a little.
                            for (a, b) in was.into_iter().zip(ends) {
                                let hang = |t: f32| a.lerp(b, t) - Vec3::Y * 3.6 * t * (1.0 - t);
                                for k in 0..5 {
                                    kit.bar(Mat::Plain, hang(k as f32 / 5.0), hang((k + 1) as f32 / 5.0), 0.045, [0.24, 0.20, 0.26]);
                                }
                            }
                        }
                        last = Some(ends);
                    });
                }
                gone += long;
            }
        }
    }
}

/// Is this open ground outside the plots?
fn dry_land(land: &Land, p: Point) -> bool {
    let edge = land.map.half - 8.0;
    !land.wet(p) && p[0].abs() < edge && p[1].abs() < edge && !inside(p, &land.map.plot) && (land.has_lot() || !inside(p, &life_towers::site::layout::EMPTY_LOT))
}

/// Do two lines come this close to each other?
fn meet(a: &[Point], b: &[Point], room: f32) -> bool {
    a.iter().any(|&p| along(p, b) < room) || b.iter().any(|&p| along(p, a) < room)
}

#[cfg(test)]
mod tests {
    use super::*;
    use life_towers::site::map::SiteMap;

    fn land(place: &str) -> Land {
        Land::new(SiteMap::load(format!("{}/assets/sites/{place}", env!("CARGO_MANIFEST_DIR")).as_ref()).unwrap())
    }

    /// The walls of a bridge never stand across another road.
    #[test]
    fn no_wall_shuts_a_road() {
        let land = land("deep-creek");
        let flat = |p: Vec3| [p.x, -p.z];
        let turn = |a: Point, b: Point, c: Point| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.0;
        let cross = |a: Point, b: Point, c: Point, d: Point| turn(a, b, c) != turn(a, b, d) && turn(c, d, a) != turn(c, d, b);
        let mut walls = 0;
        for d in &land.drives {
            let wide = if d.main { 13.0 } else { 7.5 };
            for (k, w) in d.line.windows(2).enumerate().filter(|(k, _)| d.over[*k] || d.over[k + 1]) {
                let side = (w[1] - w[0]).cross(Vec3::Y).normalize_or_zero() * wide / 2.0;
                for s in [side, -side] {
                    let (a, b) = (flat(w[0] + s), flat(w[1] + s));
                    let shut = land.map.roads.iter().enumerate().filter(|(n, r)| *n != d.road && land.drawn(r).is_some()).any(|(_, r)| r.line.windows(2).any(|q| cross(a, b, q[0], q[1])));
                    assert!(!shut, "a wall of {} stands on a road at {a:?}, piece {k}", d.road);
                    walls += 1;
                }
            }
        }
        assert!(walls > 20);
    }

    /// Where the map cuts a road in two, cars can go on, also on a road that goes around in a ring.
    #[test]
    fn roads_go_on_where_the_map_cuts_them() {
        for (place, most) in [("deep-creek", 2), ("auckland-new-lynn", 18)] {
            let land = land(place);
            let edge = land.map.half - 40.0;
            let mut shut = Vec::new();
            for (r, d) in land.drives.iter().enumerate().filter(|(_, d)| d.main) {
                for k in [0, d.line.len() - 1] {
                    if d.line[k].x.abs() < edge && d.line[k].z.abs() < edge && land.ways(r, k).next().is_none() {
                        shut.push(d.line[k]);
                    }
                }
            }
            assert!(shut.len() <= most, "{place}: {} ends, {shut:?}", shut.len());
        }
    }
}
