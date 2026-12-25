//! The real surroundings of a plot, as `tools/make_site.py` packed them. Coordinates are
//! metres east (x) and north (y) of the middle of the map.

use std::path::Path;

use serde::{Deserialize, Serialize};

pub type Point = [f32; 2];

#[derive(Clone, Debug, Deserialize, Serialize)]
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

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Road {
    pub line: Vec<Point>,
    pub kind: String,
    pub name: Option<String>,
    pub lanes: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Shop {
    pub name: String,
    pub what: String,
    pub at: Point,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Ground {
    pub step: f32,
    pub cells: usize,
    /// Metres above the usual level, row by row from the north-west corner.
    pub height: Vec<f32>,
}

/// A stream or ditch too narrow to have an outline.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Stream {
    pub line: Vec<Point>,
    pub wide: f32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SiteMap {
    /// What to call the place. Deep Creek has this in its settings.
    #[serde(default)]
    pub name: String,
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
    #[serde(default)]
    pub streams: Vec<Stream>,
    /// Is the height of `ground` that of the water where there is any? Then rivers can run downhill.
    #[serde(default)]
    pub water_in_ground: bool,
    pub places: Vec<Shop>,
    /// East, north, height.
    pub trees: Vec<[f32; 3]>,
    pub ground: Ground,
    /// Whom to thank for the map, where the site's settings do not say.
    #[serde(default)]
    pub credit: String,
    /// Date of the map data, for a place that was downloaded.
    #[serde(default)]
    pub release: String,
    /// What covers the ground, for a place without an aerial photo.
    #[serde(default)]
    pub cover: Option<Cover>,
}

/// What covers the ground, in squares, row by row from the south-west corner. The letters are `f`
/// for woods, `p` for parks and playing fields, `c` for crops, `w` for wetland, `s` for sand and bare
/// ground, `b` for land with shops, offices or works on it, and a dot for everything else.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Cover {
    pub step: f32,
    pub cells: usize,
    #[serde(with = "letters")]
    pub kinds: Vec<u8>,
}

mod letters {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&String::from_utf8_lossy(v))
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(d: D) -> Result<Vec<u8>, D::Error> {
        String::deserialize(d).map(String::into_bytes)
    }
}

impl Cover {
    /// The letter for a kind of land, as the map makers call it.
    pub fn kind(name: &str) -> Option<u8> {
        Some(match name {
            "forest" | "wood" | "mangrove" => b'f',
            "park" | "pitch" | "golf_course" | "playground" | "recreation_ground" | "cemetery" | "garden" | "dog_park" => b'p',
            "crop" | "farmland" | "orchard" => b'c',
            "wetland" => b'w',
            "barren" | "sand" | "beach" => b's',
            "commercial" | "retail" | "industrial" => b'b',
            _ => return None,
        })
    }

    fn cell(&self, p: Point) -> Option<usize> {
        let half = self.step * self.cells as f32 / 2.0;
        let [i, j] = p.map(|v| ((v + half) / self.step).floor());
        let n = self.cells as f32;
        (i >= 0.0 && j >= 0.0 && i < n && j < n).then(|| j as usize * self.cells + i as usize)
    }

    pub fn at(&self, p: Point) -> u8 {
        self.cell(p).and_then(|k| self.kinds.get(k)).copied().unwrap_or(b'.')
    }

    pub fn set(&mut self, p: Point, kind: u8) {
        if let Some(k) = self.cell(p) {
            self.kinds[k] = kind;
        }
    }

    /// Fill an area, given by outlines of which the inner ones are holes.
    pub fn paint(&mut self, kind: u8, rings: &[Vec<Point>]) {
        let half = self.step * self.cells as f32 / 2.0;
        let mut crossed: Vec<Vec<f32>> = vec![Vec::new(); self.cells];
        let row = |y: f32| (y + half) / self.step - 0.5;
        for ring in rings {
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let (low, high) = (row(a[1].min(b[1])).ceil().max(0.0), row(a[1].max(b[1])).ceil().min(self.cells as f32));
                for j in low as usize..high.max(0.0) as usize {
                    let y = (j as f32 + 0.5) * self.step - half;
                    crossed[j].push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                }
            }
        }
        for (j, mut xs) in crossed.into_iter().enumerate() {
            xs.sort_by(f32::total_cmp);
            for w in xs.chunks_exact(2) {
                let [from, to] = [w[0], w[1]].map(|x| ((x + half) / self.step - 0.5).ceil().clamp(0.0, self.cells as f32) as usize);
                self.kinds[j * self.cells + from..j * self.cells + to.max(from)].fill(kind);
            }
        }
    }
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
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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
