//! The real surroundings of a plot, as `tools/make_site.py` packed them. Coordinates are
//! metres east (x) and north (y) of the middle of the map.

use std::path::Path;

use serde::Deserialize;

pub type Point = [f32; 2];

#[derive(Clone, Debug, Deserialize)]
pub struct Building {
    /// Counter-clockwise, without repeating the first corner.
    pub outline: Vec<Point>,
    pub eaves: f32,
    pub ridge: f32,
    pub kind: String,
    pub name: Option<String>,
    /// Was its height measured, or guessed from its size?
    pub scanned: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Road {
    pub line: Vec<Point>,
    pub kind: String,
    pub name: Option<String>,
    pub lanes: Option<u32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Shop {
    pub name: String,
    pub what: String,
    pub at: Point,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Ground {
    pub step: f32,
    pub cells: usize,
    /// Metres above the usual level, row by row from the north-west corner.
    pub height: Vec<f32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SiteMap {
    /// What to call the place, and who made its map. Deep Creek has these in its settings.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub credit: String,
    /// Latitude and longitude of the middle.
    #[serde(default)]
    pub middle: Option<[f64; 2]>,
    /// Do cars keep to the left here?
    #[serde(default)]
    pub drive_left: bool,
    /// Half the width of the whole map, and of the sharp photo in its middle.
    pub half: f32,
    pub near: f32,
    pub plot: Vec<Point>,
    pub buildings: Vec<Building>,
    pub roads: Vec<Road>,
    pub water: Vec<Vec<Point>>,
    /// Height of each water in `water`. Where it is missing, the water is a river at sea level.
    #[serde(default)]
    pub water_level: Vec<f32>,
    pub places: Vec<Shop>,
    /// East, north, height.
    pub trees: Vec<[f32; 3]>,
    pub ground: Ground,
}

impl SiteMap {
    pub fn load(dir: &Path) -> Result<SiteMap, String> {
        let path = dir.join("map.json");
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Is it south of the equator, where the midday sun stands in the north?
    pub fn southern(&self) -> bool {
        self.middle.is_some_and(|m| m[0] < 0.0)
    }
}

/// Is a point inside a polygon?
pub fn inside(p: Point, ring: &[Point]) -> bool {
    let mut odd = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

/// Twice the signed area is positive for counter-clockwise rings.
pub fn area(ring: &[Point]) -> f32 {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>() / 2.0
}

pub fn middle(ring: &[Point]) -> Point {
    let n = ring.len().max(1) as f32;
    [ring.iter().map(|p| p[0]).sum::<f32>() / n, ring.iter().map(|p| p[1]).sum::<f32>() / n]
}

/// A rectangle on the ground: its middle, its length and depth, and how far it is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lot {
    pub at: Point,
    pub long: f32,
    pub deep: f32,
    /// Degrees counter-clockwise from east.
    pub turn: f32,
}

impl Lot {
    pub const fn new(x: f32, y: f32, long: f32, deep: f32, turn: f32) -> Lot {
        Lot { at: [x, y], long, deep, turn }
    }

    /// The point `u` along and `v` across from the middle.
    pub fn point(&self, u: f32, v: f32) -> Point {
        let (s, c) = self.turn.to_radians().sin_cos();
        [self.at[0] + u * c - v * s, self.at[1] + u * s + v * c]
    }

    pub fn corners(&self) -> [Point; 4] {
        let (u, v) = (self.long / 2.0, self.deep / 2.0);
        [self.point(-u, -v), self.point(u, -v), self.point(u, v), self.point(-u, v)]
    }
}

/// Where things go on the school site, laid out by hand over the photo.
pub mod layout {
    use super::Lot;

    /// The two wings of the old school.
    pub const SCHOOL: Lot = Lot::new(37.5, -100.3, 65.8, 20.0, -12.8);
    pub const ANNEX: Lot = Lot::new(53.2, -71.9, 46.0, 21.5, -13.0);
    /// The market hall stands where the main wing is; the others frame a plaza with it.
    pub const SHOPS: [Lot; 3] = [Lot::new(37.5, -100.3, 62.0, 18.0, -12.8), Lot::new(83.0, -28.0, 62.0, 18.0, 77.3), Lot::new(24.0, -59.0, 62.0, 18.0, -12.8)];
    pub const PLAZA: Lot = Lot::new(31.0, -79.8, 58.0, 18.0, -12.8);
    pub const PARKING: [Lot; 3] = [Lot::new(36.0, -18.0, 58.0, 36.0, -3.0), Lot::new(-31.0, -80.0, 28.0, 44.0, 0.0), Lot::new(20.0, -156.0, 76.0, 14.0, -12.0)];
    /// Rows of six, in the order they get built.
    pub const ROWS: [Lot; 10] = [
        Lot::new(16.0, 40.0, 39.0, 11.0, 0.0),
        Lot::new(-26.0, 40.0, 39.0, 11.0, 0.0),
        Lot::new(-68.0, 40.0, 39.0, 11.0, 0.0),
        Lot::new(6.0, 66.0, 39.0, 11.0, 0.0),
        Lot::new(-36.0, 66.0, 39.0, 11.0, 0.0),
        Lot::new(-78.0, 66.0, 39.0, 11.0, 0.0),
        Lot::new(-58.0, 12.0, 39.0, 11.0, 0.0),
        Lot::new(-37.0, 98.0, 39.0, 11.0, 0.0),
        Lot::new(-79.0, 98.0, 39.0, 11.0, 0.0),
        Lot::new(-58.0, 126.0, 39.0, 11.0, 0.0),
    ];
}
