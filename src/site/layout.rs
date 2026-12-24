//! Where everything goes on the school site, in metres on the same map as [`super::map`].
//!
//! The rules it keeps, checked for every plan in `tests/site.rs`:
//! * every road and parking space joins the main road, and no road stops dead
//! * sidewalks reach every building, the plaza, the green and the pond
//! * nothing crosses the edge of the plot or the empty lot south of the school
//! * there are at least as many parking spaces as [`Plan::stalls`] asks for
//!
//! It is a layout for a game, not an engineer's site plan. Distances follow Chesapeake's zoning
//! ordinance as copied at zoneomics.com/code/chesapeake-VA: shops stand 35 ft from the highway
//! (7-402), a space is 9 by 18 ft (19-408), and rows of homes have 15 ft side yards (6-1502).

use super::Plan;
use super::map::{Lot, Point};

/// Width of a two-way road, of the alley behind the homes, and of a sidewalk.
pub const ROAD: f32 = 7.3;
pub const ALLEY: f32 = 6.1;
pub const WALK: f32 = 1.8;
/// A parking space, 9 by 18 ft.
pub(super) const STALL: [f32; 2] = [2.743, 5.486];
/// From the middle of a parking aisle to the middle of the spaces beside it.
pub(super) const BESIDE: f32 = (ROAD + STALL[1]) / 2.0;

/// The highway side of the plot is nearly straight. Shops and parking are laid out along it, from
/// its south end: `u` metres up the highway and `v` metres in from it.
const CORNER: Point = [77.15, -130.01];
const TURN: f32 = 77.14;

fn spot(u: f32, v: f32) -> Point {
    Lot { at: CORNER, long: 0.0, deep: 0.0, turn: TURN }.point(u, v)
}

/// The two wings of the old school.
pub const SCHOOL: Lot = Lot::new(37.5, -100.3, 65.8, 20.0, -12.8);
pub const ANNEX: Lot = Lot::new(53.2, -71.9, 46.0, 21.5, -13.0);
/// Two buildings face the highway on either side of the main street. The third faces the green.
pub const SHOPS: [Lot; 3] = [Lot::new(62.75, -94.92, 50.0, 22.3, TURN), Lot::new(76.55, -34.48, 50.0, 22.3, TURN), Lot::new(8.01, -18.83, 50.0, 22.3, TURN)];

/// Rows of homes, in the order they get built. A row turned by 180 faces north.
/// There is only room for five in the sixth.
pub const ROWS: [Lot; 7] = [
    Lot::new(-43.85, 29.25, 39.0, 11.0, 0.0),
    Lot::new(4.35, 29.25, 39.0, 11.0, 0.0),
    Lot::new(-43.85, 57.35, 39.0, 11.0, 180.0),
    Lot::new(4.35, 57.35, 39.0, 11.0, 180.0),
    Lot::new(-71.5, 90.88, 39.0, 11.0, 0.0),
    Lot::new(-26.61, 90.88, 32.5, 11.0, 0.0),
    Lot::new(-38.5, -4.28, 39.0, 11.0, 180.0),
];
/// Width of one home.
pub const HOME: f32 = 6.5;
/// The first rows have garages on the alley behind them, the others beside the front door.
pub const ON_ALLEY: usize = 4;

/// Rain from the roofs and roads runs here, to the lowest corner of the plot. Its size is est.
pub const POND: [Point; 16] = [
    [-76.5, 117.4], [-66.9, 114.0], [-60.4, 113.2], [-53.2, 113.8], [-46.9, 116.2], [-43.9, 121.4], [-44.2, 129.5], [-46.9, 138.1],
    [-51.2, 146.2], [-56.9, 153.5], [-62.4, 158.4], [-67.2, 160.9], [-71.6, 160.5], [-75.3, 156.8], [-80.4, 141.4], [-79.3, 125.2],
];

/// The lot between the school and the 7-Eleven. It belongs to somebody else, until the player buys it.
pub const EMPTY_LOT: [Point; 5] = [[-27.82, -104.19], [-13.1, -133.65], [-13.17, -136.52], [68.74, -155.85], [77.15, -130.01]];

/// The loop around the homes.
const LOOP: [f32; 4] = [-73.0, 33.5, 14.0, 72.6];

#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub line: Vec<Point>,
    pub wide: f32,
    /// A street has trees along it. A parking aisle does not.
    pub street: bool,
}

/// Everything on the ground for one plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Buildings with shops. The first is the school, if that is kept.
    pub shops: Vec<Lot>,
    pub rows: Vec<Lot>,
    pub plaza: Lot,
    pub roads: Vec<Way>,
    pub walks: Vec<Vec<Point>>,
    /// Parking spaces.
    pub stalls: Vec<Lot>,
}

impl Layout {
    pub fn new(plan: &Plan, stalls: usize) -> Layout {
        let keep = plan.keep_school;
        let homes = plan.townhomes > 0;
        let mut shops = SHOPS[..plan.buildings.min(3) as usize].to_vec();
        if keep {
            shops[0] = SCHOOL;
        }
        // Rows fill up one after another.
        let mut started = 0;
        let mut rows = Vec::new();
        for r in ROWS {
            if started < plan.townhomes {
                rows.push(r);
            }
            started += in_row(&r);
        }
        // In front of the school's doors, or across the parking from the first shops.
        let plaza = if keep { Lot { at: spot(47.25, 45.0), long: 62.0, deep: 16.5, turn: TURN + 90.0 } } else { Lot { at: spot(31.0, 92.15), long: 50.0, deep: 22.3, turn: TURN } };
        let mut l = Layout { shops, rows, plaza, roads: Vec::new(), walks: Vec::new(), stalls: Vec::new() };
        l.streets(homes);
        l.parking(keep, plan.buildings, stalls);
        l.sidewalks(keep, homes, plan.buildings);
        l
    }

    /// One row of shops on the empty lot, end on to the highway, with parking beside and behind it.
    /// The parking is a dead end with room to turn at the back.
    pub fn corner() -> Layout {
        let shops = vec![Lot { at: spot(-5.9, 33.7), long: 45.6, deep: 10.6, turn: TURN + 90.0 }];
        let plaza = Lot { at: spot(-5.9, 63.5), long: 11.0, deep: 10.0, turn: TURN + 90.0 };
        let mut l = Layout { shops, rows: Vec::new(), plaza, roads: Vec::new(), walks: Vec::new(), stalls: Vec::new() };
        l.road(ROAD, false, &[spot(-22.25, -9.0), spot(-22.25, 79.6)]);
        l.road(ROAD, false, &[spot(-22.25, 76.0), spot(-2.0, 76.0)]);
        l.bays(spot(-22.25, 6.0), spot(-22.25, 72.0), [false, true]);
        l.bays(spot(-14.2, 76.0), spot(-3.0, 76.0), [true, false]);
        // It carries on the school's sidewalk along the highway.
        l.walks.push(vec![spot(1.0, 4.5), spot(-26.4, 4.5)]);
        l.walks.push(vec![spot(-12.2, 4.5), spot(-12.2, 70.0)]);
        l
    }

    pub(super) fn road(&mut self, wide: f32, street: bool, line: &[Point]) {
        self.roads.push(Way { line: line.to_vec(), wide, street });
    }

    fn streets(&mut self, homes: bool) {
        // From the highway to the green, and on by the school's old drive to Old Mill Road.
        self.road(ROAD, true, &[spot(62.0, -9.0), spot(62.0, 110.0)]);
        self.road(ROAD, true, &[
            [-16.3, -45.1], [-19.7, -52.8], [-24.6, -63.6], [-29.4, -75.2], [-33.1, -85.7], [-35.7, -95.2], [-37.0, -104.6], [-37.1, -113.9],
            [-37.1, -124.0], [-38.4, -131.9], [-40.6, -140.7], [-45.6, -155.4], [-52.2, -174.1], [-58.1, -190.8], [-62.0, -202.0],
        ]);
        // The school's other old drive, back to the highway past the 7-Eleven.
        self.road(ROAD, true, &[[-38.7, -133.0], [-26.0, -141.0], [-10.0, -148.0], [76.0, -168.0]]);
        if homes {
            let [west, east, south, north] = LOOP;
            self.road(ROAD, true, &[spot(62.0, 110.0), [-2.8, south]]);
            self.road(ROAD, true, &[[west, south], [east, south], [east, north], [west, north], [west, south]]);
            self.road(ALLEY, false, &[[west, 43.3], [east, 43.3]]);
        }
    }

    fn parking(&mut self, keep: bool, buildings: u32, need: usize) {
        // Behind the shops on the highway, on both sides of the main street.
        // One new building alone needs only the south side.
        let alone = !keep && buildings == 1;
        for v in [45.65, 66.15] {
            self.road(ROAD, false, &[spot(if keep { 62.0 } else { 8.5 }, v), spot(if alone { 62.0 } else { 121.5 }, v)]);
            if !alone {
                self.bays(spot(69.2, v), spot(115.3, v), [true; 2]);
            }
            if !keep {
                self.bays(spot(12.35, v), spot(54.8, v), [true; 2]);
            }
        }
        if !keep {
            self.road(ROAD, false, &[spot(8.5, 45.65), spot(8.5, 66.15)]);
        }
        if !alone {
            self.road(ROAD, false, &[spot(121.5, 45.65), spot(121.5, 66.15)]);
        }
        // Keeping the school leaves less room there, so parking takes the third building's place.
        if keep {
            self.road(ROAD, false, &[spot(62.0, 87.95), spot(121.5, 87.95), spot(121.5, 66.15)]);
            self.bays(spot(69.2, 87.95), spot(115.3, 87.95), [true; 2]);
        }
        // Along the old drive by the 7-Eleven.
        self.bays([-10.0, -148.0], [16.8, -154.23], [true, false]);
        self.bays([-10.0, -148.0], [61.9, -164.72], [false, true]);
        // At the bend in the highway.
        if buildings > 1 {
            self.road(ROAD, false, &[spot(134.3, 12.0), spot(134.3, 45.65), spot(121.5, 45.65)]);
            self.bays(spot(134.3, 12.0), spot(134.3, 39.5), [true; 2]);
        }
        // On the old ball field, only if the rest is not enough.
        if self.stalls.len() < need {
            self.road(ROAD, false, &[[-23.4, -61.0], [-61.5, -61.0], [-61.5, -154.0], [-45.1, -154.0]]);
            self.bays([-61.5, -65.2], [-61.5, -147.95], [false, true]);
            self.bays([-61.5, -65.2], [-61.5, -150.4], [true, false]);
        }
    }

    /// Parking spaces beside an aisle, to its left and to its right, with a tree after every ten.
    fn bays(&mut self, a: Point, b: Point, sides: [bool; 2]) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let line = Lot { at: a, long: 0.0, deep: 0.0, turn: dy.atan2(dx).to_degrees() };
        let room = (dx.hypot(dy) / STALL[0]) as usize;
        for k in (0..room).filter(|k| k % 11 != 10) {
            for (_, side) in sides.into_iter().zip([1.0, -1.0]).filter(|s| s.0) {
                self.stalls.push(Lot { at: line.point((k as f32 + 0.5) * STALL[0], side * BESIDE), long: STALL[0], deep: STALL[1], turn: line.turn });
            }
        }
    }

    fn sidewalks(&mut self, keep: bool, homes: bool, buildings: u32) {
        let mut walk = |line: &[Point]| self.walks.push(line.to_vec());
        let [west, east, south, north] = LOOP;
        // How far the middle of a sidewalk is from the middle of the road beside it.
        let off = 5.1;
        // Along the highway and both sides of the main street.
        walk(&[spot(1.0, 4.5), spot(120.0, 4.5), spot(141.0, 7.0), spot(145.2, 10.0)]);
        walk(&[spot(57.2, 4.5), spot(57.2, 105.2)]);
        walk(&[spot(66.8, 4.5), spot(66.8, 114.8)]);
        // To the doors, front and back.
        if keep {
            walk(&[spot(57.2, 45.0), spot(30.0, 45.0)]);
            walk(&[spot(66.8, 76.8), spot(118.0, 76.8)]);
        } else {
            walk(&[spot(31.0, 4.5), spot(31.0, 11.0)]);
            walk(&[spot(6.0, 34.7), spot(57.2, 34.7)]);
            walk(&[spot(6.0, 78.5), spot(118.0, 78.5)]);
            walk(&[spot(6.0, 105.2), spot(57.2, 105.2)]);
            walk(&[spot(31.0, 103.0), [-36.0, -72.0]]);
        }
        if buildings > 1 {
            walk(&[spot(93.0, 4.5), spot(93.0, 11.0)]);
            walk(&[spot(66.8, 34.7), spot(118.0, 34.7)]);
        }
        walk(&[spot(57.2, 105.2), spot(118.0, 105.2)]);
        // Around the green, and down to Old Mill Road and the old drive.
        walk(&[spot(57.2, 105.2), [-36.0, -72.0], [-40.0, -54.0], [-58.0, -50.0], [-54.0, -30.0], [-30.0, -22.0], spot(100.0, 114.8), spot(66.8, 114.8)]);
        walk(&[[-36.0, -72.0], [-43.5, -103.0], [-41.5, -128.0], [-55.2, -167.0], [-59.0, -178.0]]);
        walk(&[[-41.5, -128.0], [-30.2, -150.6], [-14.2, -157.6], [64.0, -175.6]]);
        if homes {
            walk(&[spot(118.0, 105.2), [2.5, south + off]]);
            walk(&[spot(100.0, 114.8), [-7.8, south]]);
            let ring = [west + off, east - off, south + off, north - off];
            walk(&[[ring[0], ring[2]], [ring[1], ring[2]], [ring[1], ring[3]], [ring[0], ring[3]], [ring[0], ring[2]]]);
            walk(&[[west, south - off], [east, south - off]]);
            walk(&[[west - off, north + off], [east, north + off]]);
            // To the pond, and round the bend to the highway.
            walk(&[[-47.4, north - off], [-47.4, 114.5]]);
            walk(&[spot(145.2, 10.0), spot(145.2, 46.0), [east - 1.0, south - off]]);
            for row in 0..self.rows.len() {
                let r = ROWS[row];
                let front = r.point(0.0, -r.deep / 2.0);
                let street = [south + off, south + off, north - off, north - off, north + off, north + off, south - off][row];
                self.walks.push(vec![[front[0], street], front]);
            }
        } else {
            walk(&[[-54.0, -30.0], [-58.0, 40.0], [-47.4, 114.5]]);
        }
    }

    /// How far a point is from the nearest road's edge. Less than nothing on a road.
    pub fn to_road(&self, p: Point) -> f32 {
        self.roads.iter().map(|w| along(p, &w.line) - w.wide / 2.0).fold(f32::MAX, f32::min)
    }

    pub fn to_walk(&self, p: Point) -> f32 {
        self.walks.iter().map(|w| along(p, w) - WALK / 2.0).fold(f32::MAX, f32::min)
    }

    /// Is there nothing here but grass, for `room` metres around?
    pub fn free(&self, p: Point, room: f32) -> bool {
        let built = |l: &Lot, more: f32| super::map::inside(p, &Lot { long: l.long + 2.0 * (room + more), deep: l.deep + 2.0 * (room + more), ..*l }.corners());
        self.to_road(p) > room
            && self.to_walk(p) > room
            && !self.shops.iter().chain(&self.rows).any(|l| built(l, 2.0))
            && !self.stalls.iter().chain([&self.plaza]).any(|l| built(l, 0.0))
            && !super::map::inside(p, &POND)
    }
}

/// How many homes a row holds.
pub fn in_row(r: &Lot) -> u32 {
    (r.long / HOME).round() as u32
}

/// Distance from a point to a line of several pieces.
pub fn along(p: Point, line: &[Point]) -> f32 {
    line.windows(2)
        .map(|w| {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let t = (((p[0] - w[0][0]) * dx + (p[1] - w[0][1]) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
            (p[0] - w[0][0] - t * dx).hypot(p[1] - w[0][1] - t * dy)
        })
        .fold(f32::MAX, f32::min)
}
