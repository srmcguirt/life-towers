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
    /// Half the width of the whole map, and of the sharp photo in its middle.
    pub half: f32,
    pub near: f32,
    pub plot: Vec<Point>,
    pub buildings: Vec<Building>,
    pub roads: Vec<Road>,
    pub water: Vec<Vec<Point>>,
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
