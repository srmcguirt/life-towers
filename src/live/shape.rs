//! Outlines on a flat map in kilometres: making them simpler, cutting them, and drawing neighborhoods
//! where nobody has drawn any.

use crate::site::map::{Point, area, inside};
use crate::site::overture::Bounds;

/// From longitude and latitude to kilometres from the middle of a city, as [`crate::city::CityData::local`]
/// does it, and back.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flat {
    /// Latitude and longitude.
    pub middle: [f64; 2],
}

impl Flat {
    fn scale(&self) -> [f64; 2] {
        [111.32 * self.middle[0].to_radians().cos(), 110.95]
    }

    pub fn local(&self, [east, north]: [f64; 2]) -> [f64; 2] {
        let k = self.scale();
        [(east - self.middle[1]) * k[0], (north - self.middle[0]) * k[1]]
    }

    pub fn back(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let k = self.scale();
        [self.middle[1] + x / k[0], self.middle[0] + y / k[1]]
    }

    /// A rectangle in kilometres as longitudes and latitudes.
    pub fn bounds(&self, low: [f64; 2], high: [f64; 2]) -> Bounds {
        let ([w, s], [e, n]) = (self.back(low), self.back(high));
        [w, s, e, n]
    }

    /// An outline to the nearest metre, without its first point again at the end.
    pub fn ring(&self, all: &[[f64; 2]]) -> Vec<Point> {
        let mut out: Vec<Point> = all.iter().map(|&p| self.local(p).map(|v| (v * 1000.0).round() as f32 / 1000.0)).collect();
        out.dedup();
        if out.len() > 1 && out.first() == out.last() {
            out.pop();
        }
        out
    }
}

/// The smallest upright rectangle around some points: its low and its high corner.
pub(crate) fn around<'a>(all: impl IntoIterator<Item = &'a Point>) -> [[f64; 2]; 2] {
    all.into_iter().fold([[f64::MAX; 2], [f64::MIN; 2]], |[lo, hi], p| [[lo[0].min(p[0] as f64), lo[1].min(p[1] as f64)], [hi[0].max(p[0] as f64), hi[1].max(p[1] as f64)]])
}

pub(crate) fn far(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The same line with fewer points, nowhere further than `off` from where it was.
fn thin(line: &[Point], off: f32, out: &mut Vec<Point>) {
    let (Some(&a), Some(&b)) = (line.first(), line.last()) else { return };
    let long = (b[0] - a[0]).hypot(b[1] - a[1]);
    let away = |p: &Point| if long == 0.0 { (p[0] - a[0]).hypot(p[1] - a[1]) } else { ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])).abs() / long };
    let most = line.iter().enumerate().skip(1).take(line.len().saturating_sub(2)).map(|(k, p)| (away(p), k)).max_by(|a, b| a.0.total_cmp(&b.0));
    match most {
        Some((far, k)) if far > off => {
            thin(&line[..=k], off, out);
            thin(&line[k..], off, out);
        }
        _ => out.push(a),
    }
}

/// The same outline with fewer points.
pub(crate) fn simple(ring: &[Point], off: f32) -> Vec<Point> {
    if ring.len() < 4 {
        return ring.to_vec();
    }
    // From its first point to the one furthest away, and back.
    let k = (1..ring.len()).max_by(|&a, &b| { let f = |k: usize| (ring[k][0] - ring[0][0]).hypot(ring[k][1] - ring[0][1]); f(a).total_cmp(&f(b)) }).expect("it has points");
    let mut out = Vec::new();
    thin(&ring[..=k], off, &mut out);
    let back: Vec<Point> = ring[k..].iter().chain(ring.first()).copied().collect();
    thin(&back, off, &mut out);
    if out.len() < 3 { ring.to_vec() } else { out }
}

/// The part of an outline that is on the left of a line through `at` that runs along `along`.
fn cut(ring: &[Point], at: [f64; 2], along: [f64; 2]) -> Vec<Point> {
    let side = |p: Point| along[0] * (p[1] as f64 - at[1]) - along[1] * (p[0] as f64 - at[0]);
    let mut out = Vec::with_capacity(ring.len() + 2);
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        let (u, v) = (side(a), side(b));
        if u >= 0.0 {
            out.push(a);
        }
        if (u >= 0.0) != (v >= 0.0) {
            let t = (u / (u - v)) as f32;
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    out
}

/// A spot where people live or work.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    pub at: [f64; 2],
    pub weight: f64,
}

/// Divide spots into about `n` neighborhoods that weigh about the same. For each spot the number of its
/// neighborhood, and the middle of each neighborhood.
pub(crate) fn divide(spots: &[Spot], n: usize) -> (Vec<usize>, Vec<[f64; 2]>) {
    // Begin with equal parts of a line that winds through all of the land.
    let [low, high] = spots.iter().fold([[f64::MAX; 2], [f64::MIN; 2]], |[lo, hi], s| [[lo[0].min(s.at[0]), lo[1].min(s.at[1])], [hi[0].max(s.at[0]), hi[1].max(s.at[1])]]);
    let wide = (high[0] - low[0]).max(high[1] - low[1]).max(1e-6);
    let mut order: Vec<usize> = (0..spots.len()).collect();
    order.sort_by_key(|&i| (winding([0, 1].map(|k| ((spots[i].at[k] - low[k]) / wide * 1023.0) as u32)), i));
    let all: f64 = spots.iter().map(|s| s.weight).sum();
    let mut of = vec![0; spots.len()];
    let mut seen = 0.0;
    for &i in &order {
        of[i] = ((seen + spots[i].weight / 2.0) / all.max(1e-9) * n as f64) as usize;
        of[i] = of[i].min(n - 1);
        seen += spots[i].weight;
    }
    let mut middles = vec![[0.0; 2]; n];
    for _ in 0..12 {
        let mut sums = vec![[0.0; 3]; n];
        for (s, &k) in spots.iter().zip(&of) {
            sums[k][0] += s.weight * s.at[0];
            sums[k][1] += s.weight * s.at[1];
            sums[k][2] += s.weight;
        }
        for (m, s) in middles.iter_mut().zip(&sums).filter(|(_, s)| s[2] > 0.0) {
            *m = [s[0] / s[2], s[1] / s[2]];
        }
        let near = Near::new(&middles);
        for (s, k) in spots.iter().zip(&mut of) {
            *k = near.nearest(s.at);
        }
    }
    // Leave out the ones that ended up with nobody.
    let mut used: Vec<usize> = of.clone();
    used.sort_unstable();
    used.dedup();
    let new = |k: usize| used.binary_search(&k).expect("it is used");
    (of.iter().map(|&k| new(k)).collect(), used.iter().map(|&k| middles[k]).collect())
}

/// How far along a line that winds through a square of 1024 by 1024 (a Hilbert curve) a point is.
fn winding([mut x, mut y]: [u32; 2]) -> u32 {
    let mut d = 0;
    let mut s = 512;
    while s > 0 {
        let (rx, ry) = ((x & s > 0) as u32, (y & s > 0) as u32);
        d += s * s * ((3 * rx) ^ ry);
        if ry == 0 {
            if rx == 1 {
                (x, y) = (1023 - x, 1023 - y);
            }
            (x, y) = (y, x);
        }
        s /= 2;
    }
    d
}

/// The land that is nearer to each middle than to any other, within some outlines. A middle outside all
/// of them has none.
pub(crate) fn split(border: &[Vec<Point>], middles: &[[f64; 2]]) -> Vec<Vec<Point>> {
    let home = |m: [f64; 2]| border.iter().filter(|r| inside([m[0] as f32, m[1] as f32], r)).max_by(|a, b| area(a).abs().total_cmp(&area(b).abs()));
    middles.iter().map(|&m| {
        let Some(ring) = home(m) else { return Vec::new() };
        let mut out = ring.clone();
        let mut others: Vec<[f64; 2]> = middles.iter().copied().filter(|&o| o != m).collect();
        others.sort_by(|a, b| far(*a, m).total_cmp(&far(*b, m)));
        for o in others {
            // Nothing that is this far away can still reach it.
            let reach = out.iter().map(|p| far([p[0] as f64, p[1] as f64], m)).fold(0.0, f64::max);
            if far(o, m) > 2.0 * reach {
                break;
            }
            let half = [(m[0] + o[0]) / 2.0, (m[1] + o[1]) / 2.0];
            out = cut(&out, half, [m[1] - o[1], o[0] - m[0]]);
        }
        out.iter_mut().for_each(|p| *p = p.map(|v| (v * 1000.0).round() / 1000.0));
        out.dedup();
        if out.len() < 3 { Vec::new() } else { out }
    }).collect()
}

/// Points sorted into squares, to find those near a place.
pub(crate) struct Near {
    all: Vec<[f64; 2]>,
    low: [f64; 2],
    step: f64,
    wide: usize,
    cells: Vec<Vec<u32>>,
}

impl Near {
    pub fn new(all: &[[f64; 2]]) -> Near {
        let low = all.iter().fold([f64::MAX; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
        let high = all.iter().fold([f64::MIN; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
        let side = (high[0] - low[0]).max(high[1] - low[1]).max(1e-6);
        let wide = ((all.len() as f64).sqrt().ceil() as usize).clamp(1, 1000);
        let mut n = Near { all: all.to_vec(), low, step: side / wide as f64 * 1.000001, wide, cells: vec![Vec::new(); wide * wide] };
        for (i, p) in all.iter().enumerate() {
            let [x, y] = n.cell(*p).map(|v| v as usize);
            let k = y * n.wide + x;
            n.cells[k].push(i as u32);
        }
        n
    }

    fn cell(&self, p: [f64; 2]) -> [i64; 2] {
        [0, 1].map(|k| (((p[k] - self.low[k]) / self.step).floor() as i64).clamp(0, self.wide as i64 - 1))
    }

    /// The numbers of the points within some distance.
    pub fn within(&self, p: [f64; 2], reach: f64) -> impl Iterator<Item = usize> + '_ {
        let ([x0, y0], [x1, y1]) = (self.cell([p[0] - reach, p[1] - reach]), self.cell([p[0] + reach, p[1] + reach]));
        (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (y * self.wide as i64 + x) as usize)).flat_map(|k| &self.cells[k]).map(|&i| i as usize).filter(move |&i| far(self.all[i], p) <= reach)
    }

    /// The number of the nearest point.
    pub fn nearest(&self, p: [f64; 2]) -> usize {
        let mut reach = self.step;
        loop {
            if let Some(i) = self.within(p, reach).min_by(|&a, &b| far(self.all[a], p).total_cmp(&far(self.all[b], p)).then(a.cmp(&b))) {
                return i;
            }
            reach *= 2.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighborhoods_share_the_town_between_them() {
        // An L-shaped town whose people live on a grid, twice as many in the south.
        let border = vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [4.0, 4.0], [4.0, 10.0], [0.0, 10.0]]];
        let spots: Vec<Spot> = (0..100).flat_map(|x| (0..100).map(move |y| [0.05 + x as f64 * 0.1, 0.05 + y as f64 * 0.1])).filter(|p| inside([p[0] as f32, p[1] as f32], &border[0])).map(|at| Spot { at, weight: if at[1] < 4.0 { 2.0 } else { 1.0 } }).collect();
        let (of, middles) = divide(&spots, 12);
        assert_eq!((of.len(), middles.len()), (spots.len(), 12));
        let all: f64 = spots.iter().map(|s| s.weight).sum();
        for k in 0..12 {
            let share = spots.iter().zip(&of).filter(|(_, o)| **o == k).map(|(s, _)| s.weight).sum::<f64>() / all * 12.0;
            assert!((0.4..1.8).contains(&share), "{k}: {share}");
        }
        let rings = split(&border, &middles);
        assert!((rings.iter().map(|r| area(r).abs()).sum::<f32>() - 64.0).abs() < 0.2);
        for (s, &k) in spots.iter().zip(&of) {
            let at = [s.at[0] as f32, s.at[1] as f32];
            let near = rings[k].windows(2).any(|w| crate::site::layout::along(at, w) < 0.01);
            assert!(inside(at, &rings[k]) || near, "{at:?} belongs to {k}");
        }
        assert_eq!(divide(&spots, 12).1, middles);
        assert!(split(&border, &[[8.0, 8.0], [1.0, 1.0]])[0].is_empty());
    }

    #[test]
    fn a_simpler_outline_stays_close_to_the_old_one() {
        let round: Vec<Point> = (0..400).map(|k| { let a = k as f32 / 400.0 * std::f32::consts::TAU; [5.0 * a.cos(), 5.0 * a.sin()] }).collect();
        let new = simple(&round, 0.05);
        assert!(new.len() < 40 && (area(&new) - area(&round)).abs() < 1.5, "{} points, {}", new.len(), area(&new));
        let square = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        assert_eq!(simple(&square, 0.01), square);
    }

    #[test]
    fn a_flat_map_leads_back_to_where_it_began() {
        let flat = Flat { middle: [53.48, -6.15] };
        let p = [-6.2, 53.5];
        let back = flat.back(flat.local(p));
        assert!((back[0] - p[0]).abs() < 1e-12 && (back[1] - p[1]).abs() < 1e-12);
    }
}
