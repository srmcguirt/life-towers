//! The neighbors' buildings, drawn from their real outlines and heights. Everything else about them
//! is made up from their size and kind, and always the same for the same building: which way the roof
//! slopes, where the door is, and who left the light on. They stay quieter than what the player owns.

use life_towers::site::map::{Building, Lot, Point, area, inside, middle};

use super::kit::{Care, Dice, Kit, Mat, Tint, at};
use super::scene::{CLOSE, CONCRETE, LAMP, Land, PANE};

const TRIM: Tint = [0.93, 0.92, 0.88];
const BRICKS: Tint = [0.66, 0.40, 0.33];

/// Rectangles that cover an outline, the biggest first, along its longest wall. They may lie over
/// each other: a roof on each of them makes the roof of the whole building.
fn wings(ring: &[Point]) -> Option<Vec<Lot>> {
    let edge = |k: usize| (ring[k], ring[(k + 1) % ring.len()]);
    let span = |k: usize| { let (a, b) = edge(k); (b[0] - a[0]).hypot(b[1] - a[1]) };
    let (a, b) = edge((0..ring.len()).max_by(|&i, &j| span(i).total_cmp(&span(j)))?);
    let turn = (b[1] - a[1]).atan2(b[0] - a[0]);
    let (s, c) = turn.sin_cos();
    let local: Vec<Point> = ring.iter().map(|p| [p[0] * c + p[1] * s, p[1] * c - p[0] * s]).collect();
    // Cut it up wherever it has a corner.
    let cuts = |k: usize| {
        let mut v: Vec<f32> = local.iter().map(|p| p[k]).collect();
        v.sort_by(f32::total_cmp);
        let (low, high) = (v[0], v[v.len() - 1]);
        let mut out = vec![low];
        for x in v {
            if x - out[out.len() - 1] > 0.9 && high - x > 0.9 {
                out.push(x);
            }
        }
        out.push(high);
        out
    };
    let (xs, ys) = (cuts(0), cuts(1));
    let (n, m) = (xs.len() - 1, ys.len() - 1);
    if n * m == 0 || n > 14 || m > 14 {
        return None;
    }
    let cell = |k: usize| (xs[k % n + 1] - xs[k % n]) * (ys[k / n + 1] - ys[k / n]);
    // How many of four spots in a piece are inside the outline.
    let spots = |k: usize| {
        let on = |v: &[f32], i: usize, t: f32| v[i] + (v[i + 1] - v[i]) * t;
        [[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]].iter().filter(|t| inside([on(&xs, k % n, t[0]), on(&ys, k / n, t[1])], &local)).count()
    };
    let found: Vec<usize> = (0..n * m).map(spots).collect();
    let size = area(ring).abs();
    // Round and slanting buildings are not made of rectangles.
    let odd: f32 = (0..n * m).filter(|&k| !matches!(found[k], 0 | 4)).map(cell).sum();
    let full: Vec<bool> = found.iter().map(|&c| c > 2).collect();
    let covered: f32 = (0..n * m).filter(|&k| full[k]).map(cell).sum();
    if odd > 0.2 * size || !(0.86..1.16).contains(&(covered / size.max(1.0))) {
        return None;
    }
    let mut open = full.clone();
    let mut out: Vec<Lot> = Vec::new();
    while out.len() < 5 && (0..n * m).filter(|&k| open[k]).map(cell).sum::<f32>() > 0.03 * size {
        let mut best = (0.0, [0; 4]);
        for x0 in 0..n {
            for y0 in 0..m {
                let mut right = n;
                for y1 in y0..m {
                    right = (x0..right).find(|&x| !full[y1 * n + x]).unwrap_or(right);
                    if right == x0 {
                        break;
                    }
                    let (mut new, mut all) = (0.0, 0.0);
                    for y in y0..=y1 {
                        for x in x0..right {
                            all += cell(y * n + x);
                            new += if open[y * n + x] { cell(y * n + x) } else { 0.0 };
                        }
                    }
                    // What is still bare counts, and between equals the bigger one.
                    if new + 0.05 * all > best.0 && new > 1.0 {
                        best = (new + 0.05 * all, [x0, right, y0, y1 + 1]);
                    }
                }
            }
        }
        let [x0, x1, y0, y1] = best.1;
        if x1 == x0 {
            break;
        }
        for y in y0..y1 {
            open[y * n + x0..y * n + x1].fill(false);
        }
        let (long, deep) = (xs[x1] - xs[x0], ys[y1] - ys[y0]);
        let (mx, my) = ((xs[x0] + xs[x1]) / 2.0, (ys[y0] + ys[y1]) / 2.0);
        let lot = Lot { at: [mx * c - my * s, my * c + mx * s], long, deep, turn: turn.to_degrees() };
        if long.min(deep) > 1.6 {
            // The ridge runs along the longer side.
            out.push(if deep > long { Lot { long: deep, deep: long, turn: lot.turn + 90.0, ..lot } } else { lot });
        }
    }
    (!out.is_empty()).then_some(out)
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    Gable,
    Hip,
    /// Under another part of the roof.
    Under,
}

struct Roof {
    /// Metres up for every metre in.
    slope: f32,
    tint: Tint,
    wall: (Mat, Tint),
    /// Boards along the edges, for the ones nearby.
    edges: bool,
}

/// A roof over one wing, with its ridge along the length. Returns the height of the ridge.
fn roof(kit: &mut Kit, l: &Lot, top: f32, ends: [End; 2], r: &Roof) -> f32 {
    let (u, v, over) = (l.long / 2.0, l.deep / 2.0, if r.edges { 0.45 } else { 0.35 });
    let (high, low) = (top + r.slope * v, top - r.slope * over);
    let p = |a: f32, b: f32, y: f32| at(l.point(a, b), y);
    // How far the eaves and the ridge reach at both ends.
    let reach = ends.map(|e| match e {
        End::Gable => (u + over, u + over),
        End::Hip => (u + over, (u - v).max(0.05 * u)),
        End::Under => (u, u),
    });
    let ([(e0, r0), (e1, r1)], w) = (reach, v + over);
    kit.quad(Mat::Shingle, [p(-e0, -w, low), p(e1, -w, low), p(r1, 0.0, high), p(-r0, 0.0, high)], r.tint);
    kit.quad(Mat::Shingle, [p(e1, w, low), p(-e0, w, low), p(-r0, 0.0, high), p(r1, 0.0, high)], r.tint);
    for (s, (end, (e, d))) in [-1.0f32, 1.0].into_iter().zip(ends.into_iter().zip(reach)) {
        match end {
            End::Hip => {
                let tip = p(d * s, 0.0, high);
                kit.quad(Mat::Shingle, [p(e * s, -w * s, low), p(e * s, w * s, low), tip, tip], r.tint);
            }
            End::Gable => {
                let tip = p(u * s, 0.0, high);
                kit.quad(r.wall.0, [p(u * s, -v * s, top), p(u * s, v * s, top), tip, tip], r.wall.1);
                if r.edges {
                    let t = 0.24;
                    for side in [-1.0f32, 1.0] {
                        let (a, b) = if side * s < 0.0 { ((-w * s, low), (0.0, high)) } else { ((0.0, high), (w * s, low)) };
                        kit.quad(Mat::Plain, [p(e * s, a.0, a.1 - t), p(e * s, b.0, b.1 - t), p(e * s, b.0, b.1), p(e * s, a.0, a.1)], TRIM);
                    }
                }
            }
            End::Under => {}
        }
    }
    if r.edges {
        let t = 0.22;
        kit.quad(Mat::Plain, [p(-e0, -w, low - t), p(e1, -w, low - t), p(e1, -w, low), p(-e0, -w, low)], TRIM);
        kit.quad(Mat::Plain, [p(e1, w, low - t), p(-e0, w, low - t), p(-e0, w, low), p(e1, w, low)], TRIM);
    }
    high
}

/// One wall, seen from outside: from `a`, `long` metres to the right.
struct Wall {
    a: Point,
    d: Point,
    long: f32,
}

impl Wall {
    /// A flat piece of something on it: between two distances along, two heights, and this far out.
    fn put(&self, kit: &mut Kit, m: Mat, [from, to]: [f32; 2], [low, high]: [f32; 2], out: f32, tint: Tint) {
        let p = |t: f32, y: f32| at(self.spot(t, out), y);
        kit.quad(m, [p(from, low), p(to, low), p(to, high), p(from, high)], tint);
    }

    fn spot(&self, t: f32, out: f32) -> Point {
        [self.a[0] + self.d[0] * t + self.d[1] * out, self.a[1] + self.d[1] * t - self.d[0] * out]
    }

    /// A box against it.
    fn block(&self, kit: &mut Kit, m: Mat, [from, to]: [f32; 2], [low, high]: [f32; 2], out: [f32; 2], tint: Tint) {
        let l = Lot { at: self.spot((from + to) / 2.0, (out[0] + out[1]) / 2.0), long: to - from, deep: out[1] - out[0], turn: self.d[1].atan2(self.d[0]).to_degrees() };
        kit.block(m, &l, low, high, tint);
    }
}

/// What a building is used for, as far as that changes how it looks.
#[derive(Clone, Copy, PartialEq)]
enum Use {
    Home,
    Shed,
    /// Shops, offices, works.
    Business,
    Church,
    School,
}

impl Use {
    fn of(b: &Building, size: f32) -> Use {
        match b.kind.as_str() {
            "commercial" | "retail" | "office" | "industrial" | "warehouse" | "supermarket" => Use::Business,
            "church" | "chapel" | "religious" => Use::Church,
            "school" | "education" => Use::School,
            "shed" | "garage" | "garages" | "roof" | "carport" | "greenhouse" => Use::Shed,
            _ if size < 45.0 => Use::Shed,
            _ if size < 420.0 || b.kind == "apartments" => Use::Home,
            _ => Use::Business,
        }
    }
}

/// The front of a home this long: how many places there are for windows, which of them the door
/// takes, and whether the last two are a garage.
fn places(long: f32) -> (usize, usize, bool) {
    let (n, garage) = ((long / 3.3) as usize, long > 10.0);
    (n, if garage { (n / 3).min(n.saturating_sub(3)) } else { n / 2 }, garage)
}

impl Land {
    pub fn neighbor(&self, kit: &mut Kit, b: &Building) {
        let ring = &b.outline;
        let c = middle(ring);
        let foot = self.base(ring);
        let size = area(ring).abs();
        let far = c[0].hypot(c[1]);
        let near = far < CLOSE;
        kit.building(foot);
        let mut r = Dice((c[0] * 7.0 + c[1] * 131.0) as i32 as u32 | 1);
        r.next();
        let used = Use::of(b, size);
        const ROOFS: [Tint; 6] = [[0.60, 0.50, 0.52], [0.50, 0.50, 0.60], [0.68, 0.57, 0.50], [0.57, 0.55, 0.60], [0.46, 0.50, 0.56], [0.74, 0.67, 0.62]];
        let cover = ROOFS[((c[0] * 3.1 + c[1] * 1.7).abs() as usize) % 6];
        let (stuff, tint) = if matches!(used, Use::Home | Use::Shed) {
            [
                (Mat::Boards, [0.93, 0.92, 0.88]),
                (Mat::Boards, [0.88, 0.85, 0.77]),
                (Mat::Boards, [0.74, 0.78, 0.82]),
                (Mat::Boards, [0.80, 0.74, 0.66]),
                (Mat::Brick, [0.70, 0.46, 0.38]),
                (Mat::Boards, [0.79, 0.82, 0.75]),
            ][(r.next() * 5.99) as usize]
        } else {
            [(Mat::Plain, [0.82, 0.78, 0.70]), (Mat::Brick, [0.74, 0.52, 0.42]), (Mat::Plain, [0.86, 0.85, 0.82])][(r.next() * 2.99) as usize]
        };
        let top = foot + b.eaves.max(2.4);
        let parts = wings(ring);
        // Big buildings are flat on top, and so are those that are not made of rectangles.
        let sloped = parts.as_ref().filter(|w| w[0].deep < 19.0 && (used != Use::Business || b.ridge - b.eaves > 0.9));

        let front = if near { self.front(ring, c) } else { None };
        // Walls reach the ground where it is lowest.
        let low = ring.iter().map(|&p| self.surface(p)).fold(foot - 0.7, f32::min) - 0.3;
        for k in 0..ring.len() {
            let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
            kit.quad(stuff, [at(p, low), at(q, low), at(q, top), at(p, top)], tint);
            let long = (q[0] - p[0]).hypot(q[1] - p[1]);
            let wall = Wall { a: p, d: [(q[0] - p[0]) / long, (q[1] - p[1]) / long], long };
            if near {
                kit.detail(|kit| self.face(kit, &wall, used, [foot, top], front.is_some_and(|f| f.0 == k), &mut r));
            } else if used != Use::Shed {
                // A few windows, some of them lit.
                for i in 0..(long / 3.6) as usize {
                    let t = (i as f32 + 0.5) * long / (long / 3.6).floor();
                    let (m, shade) = if r.next() < 0.35 { (Mat::Light, LAMP) } else { (Mat::Glass, PANE) };
                    kit.small(|kit| wall.put(kit, m, [t - 0.6, t + 0.6], [foot + 0.9, (foot + 2.2).min(top - 0.1)], 0.05, shade));
                }
            }
        }

        let Some(wings) = sloped else {
            self.flat(kit, ring, top, if matches!(used, Use::Home | Use::Shed) { 0.0 } else { 0.7 }, cover, near, &mut r);
            if used == Use::Church && near {
                self.steeple(kit, &Lot { long: 4.0, deep: 4.0, ..parts.map_or(Lot::new(c[0], c[1], 4.0, 4.0, 0.0), |w| w[0]) }, top, 1.6);
            }
            return;
        };
        // Under the slopes, for the corners that they leave open.
        self.flat(kit, ring, top - 0.05, 0.0, cover, near, &mut r);
        let main = wings[0];
        let slope = match used {
            Use::Church => 0.95,
            Use::Shed => 0.45,
            // As steep as it was measured, within reason.
            _ => (2.0 * (b.ridge - b.eaves) / main.deep).clamp(0.38, 0.85),
        };
        let look = Roof { slope, tint: cover, wall: (stuff, tint), edges: near };
        let hips = used == Use::Home && r.next() < 0.38;
        let mut ridge = top;
        for (k, &w) in wings.iter().enumerate() {
            let mut w = w;
            let mut ends = [if hips && w.long > 1.15 * w.deep { End::Hip } else { End::Gable }; 2];
            // A wing that sticks out of the main part runs in under its roof.
            let across = ((w.turn - main.turn) / 90.0).round().rem_euclid(2.0) == 1.0;
            if k > 0 && across && w.deep <= main.deep + 0.5 {
                // Where the middle of the main part is, along this wing.
                let (dx, dy) = (main.at[0] - w.at[0], main.at[1] - w.at[1]);
                let t = w.turn.to_radians();
                let mid = dx * t.cos() + dy * t.sin();
                let (from, to) = (-w.long / 2.0, w.long / 2.0);
                let half = main.deep / 2.0 + 0.6;
                let (out_low, out_high) = (mid - half > from + 0.4, mid + half < to - 0.4);
                if out_low != out_high && (from..to).contains(&mid) {
                    let (from, to) = if out_low { (from, mid) } else { (mid, to) };
                    w = Lot { at: w.point((from + to) / 2.0, 0.0), long: to - from, ..w };
                    ends = if out_low { [ends[0], End::Under] } else { [End::Under, ends[1]] };
                }
            }
            ridge = ridge.max(roof(kit, &w, top, ends, &look));
        }
        if !near {
            return;
        }
        if used == Use::Home && r.next() < 0.55 {
            let l = Lot { at: main.point(main.long * (0.16 + 0.16 * r.next()) * if r.next() < 0.5 { 1.0 } else { -1.0 }, main.deep * 0.10), long: 1.1, deep: 0.75, turn: main.turn };
            kit.block(Mat::Brick, &l, top, ridge + 0.85, BRICKS);
            kit.block(Mat::Plain, &Lot { long: 1.3, deep: 0.95, ..l }, ridge + 0.85, ridge + 1.02, CONCRETE);
        }
        if used == Use::Church {
            // The tower stands over the end that faces the street.
            let s = front.map_or(1.0, |f| { let a = main.point(1.0, 0.0); let b = main.point(-1.0, 0.0); if (a[0] - f.1[0]).hypot(a[1] - f.1[1]) < (b[0] - f.1[0]).hypot(b[1] - f.1[1]) { 1.0 } else { -1.0 } });
            self.steeple(kit, &Lot { at: main.point(s * (main.long / 2.0 - 2.2), 0.0), long: 3.4, deep: 3.4, turn: main.turn }, ridge - 1.6, 1.0);
        }
        if used == Use::Home && let Some((k, road, half)) = front {
            self.yard(kit, ring, k, road, half, &mut r);
        }
    }

    /// The wall that faces the nearest street, the closest point on the middle of that street, and
    /// how far the edge of the street is from there.
    fn front(&self, ring: &[Point], c: Point) -> Option<(usize, Point, f32)> {
        let away = |p: Point| (p[0] - c[0]).hypot(p[1] - c[1]);
        let (road, half) = self.map.roads.iter()
            .filter(|r| matches!(r.kind.as_str(), "street" | "trunk" | "primary" | "secondary" | "tertiary" | "residential" | "unclassified" | "living_street"))
            .flat_map(|r| { let half = self.drawn(r).map_or(0.0, |d| d.0 / 2.0); r.line.windows(2).map(move |w| (super::scene::nearest(c, w), half)) })
            .min_by(|a, b| away(a.0).total_cmp(&away(b.0)))
            .filter(|p| (3.0..90.0).contains(&away(p.0)))?;
        let to = [(road[0] - c[0]) / away(road), (road[1] - c[1]) / away(road)];
        let score = |k: usize| {
            let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let long = dx.hypot(dy).max(1e-3);
            (dy * to[0] - dx * to[1]) / long * long.min(9.0)
        };
        let k = (0..ring.len()).max_by(|&a, &b| score(a).total_cmp(&score(b)))?;
        (score(k) > 2.5).then_some((k, road, half))
    }

    /// Windows and doors on one wall.
    fn face(&self, kit: &mut Kit, w: &Wall, used: Use, [foot, top]: [f32; 2], front: bool, r: &mut Dice) {
        let high = top - foot;
        // Doors are where the ground in front of them is, which on a slope is below the floor.
        let step_at = |t: f32| (self.surface(w.spot(t, 0.8)) + 0.12).min(foot);
        if used == Use::Shed {
            if front && w.long > 2.4 {
                let foot = step_at(w.long / 2.0);
                w.put(kit, Mat::Plain, [w.long / 2.0 - 1.0, w.long / 2.0 + 1.0], [foot, foot + 2.0f32.min(high - 0.2)], 0.04, TRIM);
            }
            return;
        }
        let shop = used == Use::Business && front && w.long > 7.0;
        if shop {
            // Shop windows all along, under a sign.
            let (n, sign) = ((w.long / 4.2) as usize, [[0.36, 0.44, 0.52], [0.58, 0.34, 0.32], [0.34, 0.46, 0.42], [0.62, 0.54, 0.42]][(r.next() * 3.99) as usize]);
            let step = w.long / n as f32;
            let head = (foot + 2.8).min(top - 0.3);
            for i in 0..n {
                let (a, b) = (i as f32 * step + 0.35, (i + 1) as f32 * step - 0.35);
                let (m, shade) = if r.next() < 0.55 { (Mat::Light, LAMP.map(|c| c * 0.92)) } else { (Mat::Glass, PANE) };
                w.put(kit, Mat::Plain, [a - 0.12, b + 0.12], [foot + 0.25, head + 0.12], 0.03, TRIM);
                w.put(kit, m, [a, b], [foot + 0.35, head], 0.05, shade);
                w.put(kit, Mat::Plain, [(a + b) / 2.0 - 0.05, (a + b) / 2.0 + 0.05], [foot + 0.35, head], 0.07, TRIM);
            }
            if high > 3.6 {
                w.block(kit, Mat::Plain, [0.3, w.long - 0.3], [head + 0.15, head + 0.32], [0.0, 1.3], sign);
                w.block(kit, Mat::Plain, [w.long * 0.25, w.long * 0.75], [head + 0.45, (head + 1.3).min(top - 0.05)], [0.0, 0.14], sign);
            }
            if high <= 5.0 {
                return;
            }
        }
        let floors = if high > 5.0 { ((high / 2.9) as usize).min(8) } else { 1 };
        let tall = high / floors as f32;
        let n = (w.long / if used == Use::School { 2.9 } else { 3.3 }) as usize;
        let step = w.long / n.max(1) as f32;
        // Windows of one house are alike.
        let (half, trim) = if used == Use::School { (0.95, TRIM) } else { (0.55, TRIM) };
        let shut: Option<Tint> = (used == Use::Home && front && r.next() < 0.45).then(|| [[0.24, 0.30, 0.38], [0.36, 0.22, 0.22], [0.22, 0.32, 0.28]][(r.next() * 2.99) as usize]);
        let (door, garage) = if used == Use::Home && front { let p = places(w.long); (p.1, p.2) } else { (n / 2, false) };
        for f in shop as usize..floors {
            let y = foot + tall * f as f32;
            for i in 0..n {
                let t = (i as f32 + 0.5) * step;
                if f == 0 && front && matches!(used, Use::Home | Use::Church) {
                    if i == door {
                        let foot = step_at(t);
                        let paint = [[0.52, 0.20, 0.18], [0.20, 0.30, 0.40], [0.22, 0.34, 0.28], [0.42, 0.28, 0.20]][(r.next() * 3.99) as usize];
                        w.put(kit, Mat::Plain, [t - 0.68, t + 0.68], [foot, foot + 2.25], 0.03, TRIM);
                        w.put(kit, Mat::Plain, [t - 0.50, t + 0.50], [foot, foot + 2.08], 0.06, paint);
                        w.block(kit, Mat::Plain, [t - 1.2, t + 1.2], [foot - 0.8, foot + 0.05], [0.0, 1.5], CONCRETE);
                        continue;
                    }
                    if garage && i + 2 == n {
                        let [a, b] = [t + step / 2.0 - 2.4, t + step / 2.0 + 2.4];
                        let foot = step_at(t + step / 2.0);
                        w.put(kit, Mat::Plain, [a - 0.15, b + 0.15], [foot, foot + 2.35], 0.03, TRIM);
                        w.put(kit, Mat::Boards, [a, b], [foot, foot + 2.2], 0.06, [0.88, 0.86, 0.82]);
                    }
                    if garage && i + 2 >= n {
                        continue;
                    }
                }
                let (low, head) = if used == Use::Church { (y + 0.9, (y + 3.6).min(top - 0.25)) } else { (y + 0.95, (y + 2.25).min(y + tall - 0.12)) };
                // Above the sign of a shop.
                let low = if shop { low.max(foot + 4.35) } else { low };
                let (m, shade) = if r.next() < 0.33 { (Mat::Light, LAMP) } else { (Mat::Glass, PANE) };
                w.put(kit, Mat::Plain, [t - half - 0.13, t + half + 0.13], [low - 0.13, head + 0.13], 0.03, trim);
                w.put(kit, m, [t - half, t + half], [low, head], 0.05, shade);
                w.put(kit, Mat::Plain, [t - half, t + half], [(low + head) / 2.0 - 0.04, (low + head) / 2.0 + 0.04], 0.07, trim);
                if let Some(tint) = shut {
                    for s in [-1.0f32, 1.0] {
                        let m = t + s * (half + 0.36);
                        w.put(kit, Mat::Plain, [m - 0.21, m + 0.21], [low - 0.1, head + 0.1], 0.05, tint);
                    }
                }
            }
        }
    }

    /// A flat roof with an edge around it, and on big ones the machines that cool the building.
    #[allow(clippy::too_many_arguments)]
    fn flat(&self, kit: &mut Kit, ring: &[Point], top: f32, lip: f32, tint: Tint, near: bool, r: &mut Dice) {
        kit.level(Mat::Plain, &ring.iter().map(|&p| at(p, top)).collect::<Vec<_>>(), tint, false);
        if lip == 0.0 {
            return;
        }
        for k in 0..ring.len() {
            let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
            kit.quad(Mat::Plain, [at(p, top), at(q, top), at(q, top + lip), at(p, top + lip)], CONCRETE);
            kit.quad(Mat::Plain, [at(q, top), at(p, top), at(p, top + lip), at(q, top + lip)], CONCRETE);
        }
        if !near {
            return;
        }
        let edge = |k: usize, f: fn(f32, f32) -> f32, start: f32| ring.iter().map(|p| p[k]).fold(start, f);
        let (x0, x1, y0, y1) = (edge(0, f32::min, 1e9), edge(0, f32::max, -1e9), edge(1, f32::min, 1e9), edge(1, f32::max, -1e9));
        let (a, b) = (ring[0], ring[1]);
        let turn = (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
        let mut there: Vec<Point> = Vec::new();
        for _ in 0..40 {
            if there.len() >= (area(ring).abs() / 170.0) as usize || there.len() == 9 {
                break;
            }
            let p = [x0 + (x1 - x0) * r.next(), y0 + (y1 - y0) * r.next()];
            let l = Lot { at: p, long: 2.6, deep: 1.7, turn };
            let room = Lot { long: 7.0, deep: 6.0, ..l };
            if room.corners().iter().all(|&q| inside(q, ring)) && there.iter().all(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > 7.0) {
                there.push(p);
                kit.detail(|kit| {
                    kit.block(Mat::Metal, &l, top, top + 1.25, [0.70, 0.71, 0.74]);
                    kit.block(Mat::Plain, &Lot { at: l.point(-0.5, 0.0), long: 1.1, deep: 1.1, turn }, top + 1.25, top + 1.42, [0.34, 0.35, 0.40]);
                });
            }
        }
    }

    /// A white tower with a pointed roof.
    fn steeple(&self, kit: &mut Kit, l: &Lot, y: f32, size: f32) {
        let up = y + 5.0 * size;
        kit.block(Mat::Boards, l, y - 0.5, up, TRIM);
        kit.detail(|kit| {
            let c = l.corners();
            for k in 0..4 {
                let (p, q) = (c[k], c[(k + 1) % 4]);
                let w = Wall { a: p, d: [(q[0] - p[0]) / l.long, (q[1] - p[1]) / l.long], long: l.long };
                w.put(kit, Mat::Glass, [w.long * 0.3, w.long * 0.7], [up - 2.3 * size, up - 0.6 * size], 0.05, PANE);
            }
        });
        let cap = Lot { long: l.long + 0.7, deep: l.deep + 0.7, ..*l };
        kit.block(Mat::Plain, &cap, up, up + 0.3, TRIM);
        let (c, tip) = (l.corners(), at(l.at, up + 0.3 + 6.0 * size));
        for k in 0..4 {
            kit.quad(Mat::Shingle, [at(c[k], up + 0.3), at(c[(k + 1) % 4], up + 0.3), tip, tip], [0.46, 0.50, 0.58]);
        }
    }

    /// A driveway to the street with a car on it, and a few bushes under the windows.
    fn yard(&self, kit: &mut Kit, ring: &[Point], k: usize, road: Point, half: f32, r: &mut Dice) {
        let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
        let long = (q[0] - p[0]).hypot(q[1] - p[1]);
        let w = Wall { a: p, d: [(q[0] - p[0]) / long, (q[1] - p[1]) / long], long };
        let clear = |p: Point| !self.wet(p) && !inside(p, &self.map.plot) && (self.has_lot() || !inside(p, &life_towers::site::layout::EMPTY_LOT));
        // It ends at the garage, or beside the house where there is none.
        let (n, door, _) = places(long);
        let door = (door as f32 + 0.5) * long / n.max(1) as f32;
        let t = if long > 10.0 { (n as f32 - 1.0) * long / n as f32 } else { long + 2.4 };
        let (from, wide) = (w.spot(t, if long > 10.0 { 0.0 } else { -4.0 }), if long > 10.0 { 4.6 } else { 2.9 });
        let reach = (road[0] - from[0]) * w.d[1] - (road[1] - from[1]) * w.d[0];
        let across = |e: f32, s: f32| w.spot(t + e * wide / 2.0, s + if long > 10.0 { 0.0 } else { -4.0 });
        let drive = |s: f32| across(0.0, s);
        if (5.5..38.0).contains(&reach) {
            let steps = (reach / 1.5) as usize;
            let free = (0..=steps).flat_map(|k| [-1.0, 0.0, 1.0].map(|e| across(e, 1.5 * k as f32 + 0.4))).all(|p| clear(p) && !self.map.buildings.iter().any(|b| (b.outline[0][0] - p[0]).abs() < 60.0 && inside(p, &b.outline)));
            if free {
                self.patch(kit, Mat::Paving, &Lot { at: drive(reach / 2.0), long: reach, deep: wide, turn: w.d[1].atan2(w.d[0]).to_degrees() + 90.0 }, 0.17, [0.76, 0.73, 0.69]);
                // A car is parked where it does not stand on the street.
                if r.next() < 0.6 && reach - half > 6.3 {
                    let spot = drive(3.6);
                    let l = Lot { at: spot, long: 5.0, deep: 1.8, turn: w.d[1].atan2(w.d[0]).to_degrees() + if r.next() < 0.7 { 90.0 } else { 270.0 } };
                    let wheels = l.corners().map(|p| self.surface(p));
                    let (low, high) = wheels.iter().fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
                    let paint = (r.next() * 1e6) as u32;
                    // Nobody leaves a car on a steep driveway.
                    if high - low < 0.5 {
                        super::cars::car(kit, &l, (low + high) / 2.0 + 0.18, paint);
                    }
                }
            }
        }
        for i in 0..(long / 2.6) as usize {
            let s = 1.3 + 2.6 * i as f32;
            let p = w.spot(s, 1.0);
            if r.next() < 0.5 && s < t - 3.0 && (s - door).abs() > 2.3 && clear(p) {
                // The leaves reach down to the grass.
                let high = 1.1 + 0.6 * r.next();
                kit.tree(at(p, self.surface(p) - 0.32 * high), high, Care::Far, (r.next() * 1e6) as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use life_towers::site::map::SiteMap;

    fn covered(parts: &[Lot], ring: &[Point]) -> f32 {
        // The share of an outline that has a roof over it, in steps of a quarter of a metre.
        let (mut all, mut some) = (0, 0);
        for i in -80..80 {
            for j in -80..80 {
                let p = [i as f32 * 0.25 + 0.1, j as f32 * 0.25 + 0.1];
                if inside(p, ring) {
                    all += 1;
                    some += parts.iter().any(|l| inside(p, &l.corners())) as u32;
                }
            }
        }
        some as f32 / all as f32
    }

    #[test]
    fn wings_cover_a_house() {
        let square = [[0.0, 0.0], [12.0, 0.0], [12.0, 8.0], [0.0, 8.0]];
        assert_eq!(wings(&square).unwrap().len(), 1);
        let corner = [[0.0, 0.0], [14.0, 0.0], [14.0, 7.0], [6.0, 7.0], [6.0, 13.0], [0.0, 13.0]];
        let parts = wings(&corner).unwrap();
        assert_eq!(parts.len(), 2);
        assert!(parts[0].long >= parts[0].deep && covered(&parts, &corner) > 0.99);
        // A slanting one is left alone.
        assert!(wings(&[[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]]).is_none());
    }

    /// Nearly all the real houses have a roof that fits.
    #[test]
    fn real_houses_have_roofs() {
        let map = SiteMap::load(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sites/deep-creek").as_ref()).unwrap();
        let homes: Vec<_> = map.buildings.iter().filter(|b| (45.0..420.0).contains(&area(&b.outline).abs())).collect();
        let fit = homes.iter().filter(|b| wings(&b.outline).is_some()).count();
        assert!(fit as f32 > 0.9 * homes.len() as f32, "{fit} of {}", homes.len());
    }
}
