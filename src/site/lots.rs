//! Any empty lot of a city as a place to build: what fits on it, how it is laid out, and what
//! that costs there. The lot decides how much can be built, and its neighborhood what it is worth.
//!
//! It keeps the same rules as the drawn layouts in [`super::layout`]: everything stands inside the
//! lot, one driveway joins it all to a real street, and a sidewalk reaches every door.
//! It is a layout for a game, not an engineer's site plan.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use super::layout::{ALLEY, BESIDE, HOME, Layout, ROAD, STALL, WALK, along};
use super::map::{Lot, Point, inside};
use super::plan::{Plan, Site, lay_over};
use crate::city::{self, City, LotUse};
use crate::live;

macro_rules! table {
    ($name:ident { $($field:ident: $t:ty),* $(,)? }) => {
        #[derive(Clone, Debug, Deserialize)]
        #[serde(deny_unknown_fields)]
        struct $name { $($field: $t),* }
    };
}

table!(Size { most: f64, side: f32, curb: f32 });
table!(Shops { least: f64, small: f64 });
table!(Homes { per_hectare: f64, most: u32 });
table!(Price { shops: f64, homes: f64, spare: f64 });
table!(Place { rent: f64, rents: [f64; 2], income: f64, prices: [f64; 2] });
table!(Work { per_acre: f64, least: f64, patio: f64 });
table!(Rules { like: String, seller: String, credit: String, note: String, size: Size, shops: Shops, homes: Homes, land: Price, place: Place, work: Work });

/// Square metres in an acre, and square feet in a square metre.
const ACRE: f64 = 4046.86;
pub(super) const FEET: f64 = 10.7639;
/// Fineness with which a lot is measured, and how far from its street it is looked at.
const CELL: f32 = 2.0;
const REACH: [f32; 2] = [150.0, 220.0];
/// The driveway with the sidewalk beside it.
const WAY_IN: f32 = ROAD + 2.6;
/// One parking aisle with spaces on both sides, the walk along the shops, and what stays free behind them.
const AISLE: f32 = ROAD + 2.0 * STALL[1];
const FRONT: f32 = 2.6;
const BACK: f32 = 1.6;
const PATIO: f32 = 8.0;
/// From the middle of a home's street to its front wall, the home, and its yard.
const DOOR: f32 = 12.8;
const DEEP: f32 = 11.0;
const YARD: f32 = 5.0;
/// Between rows of homes: 15 ft on each side would be 9.2.
const GAP: f32 = 9.2;

/// Why nothing can be built on a lot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// There are no prices for this city yet.
    Prices,
    Taken,
    TooBig,
    NoStreet,
    TooSmall,
}

impl std::fmt::Display for No {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            No::Prices => "The game does not know what building costs in this city yet.",
            No::Taken => "Somebody has already taken it.",
            No::TooBig => "Too big for one project.",
            No::NoStreet => "No street reaches it, so there is no way in.",
            No::TooSmall => "Too small or too narrow for a building with its parking.",
        })
    }
}

/// How the lot is filled.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Fit {
    /// Buildings side by side behind each parking aisle.
    Shops { aisles: u32, abreast: u32, long: f32, deep: f32 },
    /// Homes in a row, rows side by side, and streets with homes on both sides or on one.
    Homes { row: u32, abreast: u32, sides: u32, most: u32 },
}

/// A lot and the part of it that can be built on. Points are in metres from the middle of the lot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ground {
    pub id: String,
    /// Kilometres from the middle of the city.
    pub at: [f64; 2],
    pub ring: Vec<Point>,
    pub streets: Vec<(String, Vec<Point>)>,
    /// Where the driveway leaves the street: `u` along the street and `v` into the lot count from here.
    gate: Lot,
    /// The driveway is on the right of the buildings, seen from the street.
    right: bool,
    /// How far the buildable part is from the middle of the street, and how wide and deep it is.
    set_back: f32,
    wide: f32,
    deep: f32,
    fit: Fit,
}

/// The rules by city as they are written down, those in `usual` too.
fn written() -> &'static BTreeMap<String, toml::Table> {
    static ALL: OnceLock<BTreeMap<String, toml::Table>> = OnceLock::new();
    ALL.get_or_init(|| toml::from_str(include_str!("../../config/lots.toml")).expect("config/lots.toml is valid"))
}

impl Rules {
    /// What a city does not say for itself is as in `usual`.
    fn whole(own: toml::Table) -> Result<Rules, String> {
        let mut rules = written()["usual"].clone();
        lay_over(&mut rules, own);
        rules.try_into().map_err(|e: toml::de::Error| e.to_string())
    }
}

fn rules(city: &str) -> Option<&'static Rules> {
    static ALL: Mutex<BTreeMap<String, &Rules>> = Mutex::new(BTreeMap::new());
    // A saved game can bring its own city that was found, so the name does not tell those apart.
    let (key, own) = match written().get(city).filter(|_| city != "usual") {
        Some(own) => (city.to_owned(), own),
        None => live::named(city).map(|found| (format!("{found:p}"), &found.lots))?,
    };
    Some(ALL.lock().unwrap().entry(key).or_insert_with(|| Box::leak(Box::new(Rules::whole(own.clone()).expect("they were tried when the city was opened")))))
}

/// How good one place is next to another, to some power and within limits.
fn next_to(here: f64, there: f64, power: f64, [low, high]: [f64; 2]) -> f64 {
    (here / there.max(1e-9)).powf(power).clamp(low, high)
}

impl Place {
    /// What homes sell for in one neighborhood next to another, by what people earn in each.
    fn homes(&self, here: f64, there: f64) -> f64 {
        next_to(here, there, self.income, self.prices)
    }
}

/// The rules for a city that has none of its own.
fn usual() -> &'static Rules {
    static ALL: OnceLock<Rules> = OnceLock::new();
    ALL.get_or_init(|| Rules::whole([("credit".to_owned(), "".into())].into_iter().collect()).expect("config/lots.toml is valid"))
}

/// What homes sell for in one neighborhood next to another, by the usual rules.
pub(crate) fn homes(here: f64, there: f64) -> f64 {
    usual().place.homes(here, there)
}

/// By the usual rules, what the ground costs on top of the land, for each acre, at least, and with a patio. Then how
/// many homes go on an acre.
pub(crate) fn ground() -> ([f64; 3], f64) {
    let Rules { work, homes, .. } = usual();
    ([work.per_acre, work.least, work.patio], homes.per_hectare * ACRE / 1e4)
}

/// Can lots in a city that was made from live data be built on with its prices and rules?
pub(crate) fn check(found: &live::Found) -> Result<(), String> {
    let rules = Rules::whole(found.lots.clone())?;
    for id in [&rules.like, &rules.seller] {
        Site::all().into_iter().find(|s| s.id == *id).ok_or("its lots are like no other")?.moved_to(found)?;
    }
    Ok(())
}

/// Is there room for anything on a lot, by the usual rules?
pub(crate) fn room(lot: &city::Lot) -> bool {
    static LIKE: OnceLock<&'static Site> = OnceLock::new();
    let like = LIKE.get_or_init(|| Site::all().into_iter().find(|s| s.id == usual().like).expect("the site is in config/sites"));
    Ground::find(usual(), like, lot).is_ok()
}

impl Rules {
    /// The most that fits on a level part of the lot this wide and deep.
    fn fit(&self, like: &Site, lot: &city::Lot, wide: f32, deep: f32) -> Option<Fit> {
        let room = wide - WAY_IN;
        match lot.used_for {
            LotUse::Shops => {
                let spaces = 2 * spaces(room);
                let mut best: Option<(f64, Fit)> = None;
                for (aisles, abreast) in [(1, 1), (1, 2), (2, 1), (1, 3), (3, 1)] {
                    let long = ((room - PATIO - 3.0 * (abreast - 1) as f32) / abreast as f32).min(56.0);
                    let left = (deep - aisles as f32 * (AISLE + FRONT + BACK)) / aisles as f32;
                    let parked = spaces as f64 / abreast as f64 / like.shops.stalls * 1000.0 / FEET;
                    let d = left.min(22.3).min((parked / long.max(1.0) as f64) as f32);
                    let area = (long * d) as f64 * FEET;
                    if d < 9.0 || long < 18.0 || area < self.shops.least {
                        continue;
                    }
                    let all = area * (aisles * abreast) as f64;
                    if best.is_none_or(|b| all > b.0 + 1.0) {
                        best = Some((all, Fit::Shops { aisles, abreast, long, deep: d }));
                    }
                }
                best.map(|b| b.1)
            }
            LotUse::Homes => {
                let row = ((room / HOME) as u32).min(6);
                if row < 2 {
                    return None;
                }
                let abreast = ((room + GAP) / (row as f32 * HOME + GAP)) as u32;
                let (one, two) = (ROAD / 2.0 + DOOR + DEEP + YARD, 2.0 * (DOOR + DEEP + YARD));
                let pairs = (deep / two) as u32;
                let sides = 2 * pairs + (deep - pairs as f32 * two >= one) as u32;
                let allowed = ((self.homes.per_hectare * lot.hectares) as u32).min(self.homes.most);
                let most = (row * abreast * sides).min(allowed / row * row);
                // A lot too small for a full row still has room for a pair.
                let (row, most) = if most == 0 && sides > 0 && allowed >= 2 { (allowed.min(row), allowed.min(row)) } else { (row, most) };
                (most > 0).then_some(Fit::Homes { row, abreast: if row == most { 1 } else { abreast }, sides, most })
            }
        }
    }
}

/// Parking spaces along one side of an aisle, with a tree after every ten.
fn spaces(long: f32) -> usize {
    let k = (long / STALL[0]).max(0.0) as usize;
    k - k / 11
}

impl Fit {
    /// To compare one part of a lot with another.
    fn worth(&self) -> f32 {
        match *self {
            Fit::Shops { aisles, abreast, long, deep } => (aisles * abreast) as f32 * long * deep,
            Fit::Homes { most, .. } => most as f32 * 100.0,
        }
    }
}

impl Ground {
    /// Look for the part of a lot that holds the most and can be reached from a street.
    fn find(rules: &Rules, like: &Site, lot: &city::Lot) -> Result<(Ground, String), No> {
        if lot.hectares > rules.size.most {
            return Err(No::TooBig);
        }
        let streets: Vec<Vec<Point>> = lot.streets.iter().map(|s| s.1.clone()).collect();
        let edge: Vec<Point> = lot.ring.iter().chain(lot.ring.first()).copied().collect();
        let mut best: Option<(f32, Ground, usize)> = None;
        let mut reached = false;
        for (k, line) in streets.iter().enumerate() {
            // The stretch of this street that runs nearest to the lot.
            let near = |w: &[Point]| (0..=8).map(|i| [w[0][0] + (w[1][0] - w[0][0]) * i as f32 / 8.0, w[0][1] + (w[1][1] - w[0][1]) * i as f32 / 8.0]).map(|p| (along(p, &edge), p)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            let Some((w, (far, p))) = line.windows(2).filter(|w| w[0] != w[1]).map(|w| (w, near(w))).min_by(|a, b| a.1.0.total_cmp(&b.1.0)) else { continue };
            if far > rules.size.curb {
                continue;
            }
            reached = true;
            let mut turn = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]).to_degrees();
            // The lot is on the left of a street that runs this way.
            let gate = Lot { at: p, long: 0.0, deep: 0.0, turn };
            let ahead = gate.point(0.0, 1.0);
            let side: f32 = lot.ring.iter().map(|q| (q[0] - p[0]) * (ahead[0] - p[0]) + (q[1] - p[1]) * (ahead[1] - p[1])).sum();
            if side < 0.0 {
                turn += 180.0;
            }
            let gate = Lot { turn, ..gate };
            if let Some((worth, right, [u, v, wide, deep], fit)) = search(rules, like, lot, &edge, line, &gate, best.as_ref().map_or(0.0, |b| b.0)) {
                // Everything is measured from the corner by the driveway.
                let gate = Lot { at: gate.point(if right { u + wide } else { u }, 0.0), ..gate };
                best = Some((worth, Ground { id: lot.id.clone(), at: lot.at, ring: lot.ring.clone(), streets: lot.streets.clone(), gate, right, set_back: v, wide, deep, fit }, k));
            }
        }
        let name = |k: usize| lot.streets[k].0.clone();
        best.map(|b| (b.1, name(b.2))).ok_or(if reached { No::TooSmall } else { No::NoStreet })
    }

    /// A rectangle this many metres along the street and into the lot, given by its middle.
    fn lot(&self, u: f32, v: f32, long: f32, deep: f32) -> Lot {
        Lot { at: self.point(u, v), long, deep, turn: self.gate.turn }
    }

    /// The point `u` metres past the driveway's outer edge and `v` metres from the middle of the street.
    fn point(&self, u: f32, v: f32) -> Point {
        self.gate.point(if self.right { -u } else { u }, v)
    }

    /// Where the plan goes on the lot.
    pub fn layout(&self, plan: &Plan) -> Layout {
        let (drive, walk) = (ROAD / 2.0, ROAD + 1.2);
        let mut l = Layout { shops: Vec::new(), rows: Vec::new(), plaza: self.lot(WAY_IN + 3.0, self.set_back, 0.0, 0.0), roads: Vec::new(), walks: Vec::new(), stalls: Vec::new() };
        let mut end = self.set_back;
        match self.fit {
            Fit::Shops { aisles, abreast, long, deep } => {
                let each = AISLE + FRONT + BACK + deep;
                for k in 0..aisles {
                    let first = k * abreast;
                    if first >= plan.buildings {
                        break;
                    }
                    let v = self.set_back + k as f32 * each;
                    end = v + AISLE / 2.0;
                    l.road(ROAD, false, &[self.point(drive, end), self.point(self.wide, end)]);
                    let start = self.lot(0.0, end, 0.0, 0.0);
                    let step = if self.right { -1.0 } else { 1.0 };
                    for i in (0..((self.wide - WAY_IN) / STALL[0]) as usize).filter(|i| i % 11 != 10) {
                        for side in [-BESIDE, BESIDE] {
                            l.stalls.push(Lot { at: start.point(step * (WAY_IN + (i as f32 + 0.5) * STALL[0]), side), long: STALL[0], deep: STALL[1], turn: start.turn });
                        }
                    }
                    let door = v + AISLE + 0.4 + WALK / 2.0;
                    l.walks.push(vec![self.point(walk, door), self.point(self.wide - 1.0, door)]);
                    for b in 0..abreast.min(plan.buildings - first) {
                        let u = WAY_IN + b as f32 * (long + 3.0) + long / 2.0;
                        l.shops.push(self.lot(u, v + AISLE + FRONT + deep / 2.0, long, deep));
                    }
                    if k == 0 {
                        l.plaza = self.lot(WAY_IN + abreast as f32 * (long + 3.0) - 1.0 + (PATIO - 2.0) / 2.0, v + AISLE + FRONT + 4.0, PATIO - 2.0, 8.0);
                    }
                    l.walks.push(vec![self.point(walk, self.curb()), self.point(walk, door)]);
                }
            }
            Fit::Homes { row, abreast, sides, .. } => {
                let mut left = plan.townhomes;
                let mut v = self.set_back;
                for street in 0..sides.div_ceil(2) {
                    if left == 0 {
                        break;
                    }
                    let both = sides - 2 * street > 1;
                    let middle = v + if both { YARD + DEEP + DOOR } else { ROAD / 2.0 };
                    let mut far = 0.0f32;
                    for side in 0..1 + both as u32 {
                        let mut any = false;
                        for k in 0..abreast {
                            let n = left.min(row);
                            if n == 0 {
                                break;
                            }
                            (left, any) = (left - n, true);
                            let long = n as f32 * HOME;
                            let u = WAY_IN + k as f32 * (row as f32 * HOME + GAP) + long / 2.0;
                            far = far.max(u + long / 2.0);
                            // The first rows stand beyond their street and face back to it.
                            let (off, turn) = if side == 0 { (DOOR + DEEP / 2.0, 0.0) } else { (-DOOR - DEEP / 2.0, 180.0) };
                            let r = self.lot(u, middle + off, long, DEEP);
                            l.rows.push(Lot { turn: r.turn + turn, ..r });
                        }
                        if any {
                            // Along the homes' side of the street, to the end of the last row.
                            let at = middle + if side == 0 { 5.1 } else { -5.1 };
                            l.walks.push(vec![self.point(walk, at), self.point(far, at)]);
                        }
                    }
                    l.road(ROAD, true, &[self.point(drive, middle), self.point(far, middle)]);
                    l.walks.push(vec![self.point(walk, self.curb()), self.point(walk, middle + 5.1)]);
                    end = middle;
                    v += 2.0 * (DOOR + DEEP + YARD);
                }
            }
        }
        l.road(ROAD, false, &[self.point(drive, self.meet(drive)), self.point(drive, end)]);
        l
    }

    /// Where the driveway meets the middle of the street, which may bend a little.
    fn meet(&self, u: f32) -> f32 {
        let off = |v: &f32| self.streets.iter().map(|s| along(self.point(u, *v), &s.1)).fold(f32::MAX, f32::min);
        (-25..=25).map(|k| k as f32 / 10.0).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0.0)
    }

    /// Direction from the street into the lot, in degrees clockwise from north.
    pub fn facing(&self) -> f32 {
        -self.gate.turn
    }

    /// Where the driveway leaves the street.
    pub fn way_in(&self) -> Point {
        self.point(ROAD / 2.0, 0.0)
    }

    /// The middle of the part that can be built on, and how far it reaches.
    pub fn middle(&self) -> (Point, f32) {
        (self.point(self.wide / 2.0, self.set_back + self.deep / 2.0), self.wide.max(self.deep))
    }

    /// Where the sidewalk begins, at the edge of the street.
    fn curb(&self) -> f32 {
        (ALLEY / 2.0 + 0.5).min(self.set_back)
    }

    /// Acres that the plan's buildings, streets and yards take up when all of it is built.
    fn used(&self) -> f64 {
        (self.wide * self.deep) as f64 / ACRE
    }
}

/// The best rectangle behind one street, as its worth, whether the driveway is on its right, its left
/// end, distance from the street, width and depth, and what fits.
fn search(rules: &Rules, like: &Site, lot: &city::Lot, edge: &[Point], street: &[Point], gate: &Lot, beat: f32) -> Option<(f32, bool, [f32; 4], Fit)> {
    let (cols, rows) = ((2.0 * REACH[0] / CELL) as usize, (REACH[1] / CELL) as usize);
    let spot = |i: usize, j: usize| [(i as f32 + 0.5) * CELL - REACH[0], (j as f32 + 0.5) * CELL];
    // A cell counts when all of it is far enough from the edge.
    let margin = rules.size.side + CELL * 0.71;
    let mut found: Option<(f32, bool, [f32; 4], Fit)> = None;
    let mut open = vec![0usize; cols + 1];
    for j in 0..rows {
        for (i, o) in open[..cols].iter_mut().enumerate() {
            let [u, v] = spot(i, j);
            let p = gate.point(u, v);
            *o = if inside(p, &lot.ring) && along(p, edge) > margin && along(p, street) > ROAD / 2.0 + 2.0 { *o + 1 } else { 0 };
        }
        // The largest rectangles whose far side is this line of cells.
        let mut stack: Vec<usize> = Vec::new();
        for i in 0..=cols {
            while let Some(&top) = stack.last().filter(|&&s| open[s] >= open[i]) {
                stack.pop();
                let from = stack.last().map_or(0, |s| s + 1);
                let (wide, deep) = ((i - from) as f32 * CELL, open[top] as f32 * CELL);
                let (u, v) = (from as f32 * CELL - REACH[0], (j + 1 - open[top]) as f32 * CELL);
                let Some(fit) = rules.fit(like, lot, wide, deep) else { continue };
                // A little less far from the street is better, if as much fits.
                let worth = fit.worth() - 0.1 * v;
                if worth <= found.as_ref().map_or(beat, |f| f.0) {
                    continue;
                }
                let way = |right: bool| way_in(lot, edge, street, gate, if right { u + wide - WAY_IN } else { u }, v, rules.size.curb);
                if let Some(right) = [false, true].into_iter().find(|&r| way(r)) {
                    found = Some((worth, right, [u, v, wide, deep], fit));
                }
            }
            stack.push(i);
        }
    }
    found
}

/// Can a driveway run straight from the street to a place on the lot, over nobody else's land?
fn way_in(lot: &city::Lot, edge: &[Point], street: &[Point], gate: &Lot, u: f32, v: f32, curb: f32) -> bool {
    // The street has to pass here, not only somewhere else.
    if along(gate.point(u + ROAD / 2.0, 0.0), street) > 2.0 || along(gate.point(u + WAY_IN, 0.0), street) > 4.0 {
        return false;
    }
    // Nor may it miss the end of the street.
    if (-25..=25).all(|k| along(gate.point(u + ROAD / 2.0, k as f32 / 10.0), street) > 0.5) {
        return false;
    }
    [u, u + WAY_IN / 2.0, u + WAY_IN].into_iter().all(|u| {
        let mut out = 0.0;
        for k in 0..(v / CELL) as usize {
            let far = (k as f32 + 0.5) * CELL;
            let p = gate.point(u, v - far);
            if !inside(p, &lot.ring) && along(p, edge) > 0.5 {
                out += CELL;
                // Whatever lies between the lot and its street belongs to the street, if it is no wider than one.
                if v - far > curb {
                    return false;
                }
            } else if out > 0.0 {
                return false;
            }
        }
        true
    })
}

/// Whom to thank for the list of lots in a city.
pub fn credit(city: &str) -> &'static str {
    rules(city).map_or("", |r| &r.credit)
}

/// Anything else the player should know about prices there.
pub fn note(city: &str) -> &'static str {
    rules(city).map_or("", |r| &r.note)
}

/// Is there room for anything on this lot? Its price is another matter, and takes longer to work out.
pub fn fits(city: &str, lot: &city::Lot) -> bool {
    let like = rules(city).and_then(|r| Site::moved(&r.like, city).map(|s| (r, s)));
    like.is_some_and(|(r, s)| Ground::find(r, s, lot).is_ok())
}

/// What a building earns at one place in a city, and what it takes to put it there.
pub(super) struct Spot {
    /// The site that the city's figures are from.
    pub like: &'static Site,
    /// Rent there next to that site.
    pub rents: f64,
    /// Dollars for the land under each square foot of a shop.
    pub land: f64,
    /// Driveways, water, power and drains, at least.
    pub works: f64,
}

/// How a place in a city compares, at the prices the game began with. There is no answer without prices for the city.
pub(super) fn spot(slug: &str, city: &City, at: [f64; 2]) -> Option<Spot> {
    let rules = rules(slug)?;
    let like = Site::moved(&rules.like, slug)?;
    let rents = next_to(city.trade(at), city.trade(city.data.local(like.at)), rules.place.rent, rules.place.rents);
    Some(Spot { like, rents, land: rules.land.shops * rents, works: rules.work.least })
}

impl Site {
    /// The project that an empty lot has room for, at the prices the game began with.
    pub fn on_lot(slug: &str, city: &City, lot: &city::Lot) -> Result<Site, No> {
        if lot.taken.is_some() {
            return Err(No::Taken);
        }
        let rules = rules(slug).ok_or(No::Prices)?;
        let seller = Site::moved(&rules.seller, slug).ok_or(No::Prices)?;
        let like = Site::moved(&rules.like, slug).ok_or(No::Prices)?;
        let (ground, street) = Ground::find(rules, like, lot)?;
        // How good a place it is for shops and for homes, next to the site the figures are from.
        let home = city.data.local(like.at);
        let Spot { rents, .. } = spot(slug, city, lot.at).ok_or(No::Prices)?;
        let income = |at| city.data.zones[city.data.zone_at(at)].income;
        let prices = rules.place.homes(income(lot.at), income(home));

        let mut s = seller.clone();
        s.townhomes = like.townhomes.clone();
        s.player = like.player.clone();
        let acres = lot.hectares * 1e4 / ACRE;
        s.id = format!("{slug} {}", lot.id);
        s.city = slug.to_owned();
        s.land.acres = acres;
        s.site.works = (rules.work.per_acre * ground.used()).max(rules.work.least);
        s.site.park = rules.work.patio;
        s.site.streets = (ground.set_back * ROAD) as f64 * FEET;
        let spare = rules.land.spare * (acres - ground.used()).max(0.0);
        let street = if street.is_empty() { format!("Lot {}", lot.id) } else { street };
        s.address = format!("{street}, {}", city.data.name);
        match ground.fit {
            Fit::Shops { aisles, abreast, long, deep } => {
                (s.shops.most, s.townhomes.most) = (aisles * abreast, 0);
                s.shops.building = ((long * deep) as f64 * FEET / 100.0).floor() * 100.0;
                s.shops.bay = s.shops.building / super::village::BAYS as f64;
                let small = (like.shops.bay / s.shops.bay).powf(rules.shops.small);
                s.shops.rent = like.shops.rent * small * rents;
                // What a business pays in the simulation is the same everywhere. What that is in dollars is not.
                s.economy.credit = like.economy.credit * s.shops.bay / like.shops.bay * small * rents;
                s.land.price = rules.land.shops * s.shops.building * s.shops.most as f64 * rents + spare;
                s.name = format!("{street} Shops");
                s.story = "An empty lot that is meant for shops or offices. There is no vote to win.".into();
            }
            Fit::Homes { row, most, .. } => {
                (s.shops.most, s.townhomes.row, s.townhomes.most) = (0, row, most);
                s.townhomes.price = like.townhomes.price * prices;
                s.land.price = rules.land.homes * s.townhomes.price * most as f64 + spare;
                s.name = format!("{street} Homes");
                s.story = "An empty lot that is meant for homes. There is no vote to win. Once every home is sold, the project is finished.".into();
            }
        }
        s.land.price = (s.land.price / 5_000.0).round() * 5_000.0;
        s.lot = Some(ground);
        Ok(s)
    }
}
