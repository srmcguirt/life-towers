//! Cars: a few makes in a few colors, and how they get around. They keep to their lane and their
//! distance, slow down for corners, and turn into the streets that are really there.

use std::sync::Arc;

use bevy::prelude::*;
use life_towers::site::map::Lot;

use super::{Ground, Real};
use super::kit::{Dice, Ink, Kit, Mat, Tint, at};
use super::scene::Land;

/// The shape of a car, in metres.
struct Make {
    long: f32,
    wide: f32,
    /// Heights of the hood, the trunk, the bottom of the windows and the roof.
    hood: f32,
    trunk: f32,
    belt: f32,
    roof: f32,
    /// Where the cabin begins and ends, from the middle: the rear glass at its foot and at its top,
    /// then the windshield at its top and at its foot.
    cabin: [f32; 4],
    load: Load,
}

#[derive(Clone, Copy, PartialEq)]
enum Load {
    None,
    /// The open bed of a pickup.
    Bed,
    /// The box of a delivery truck.
    Cargo,
}

const MAKES: [Make; 7] = [
    // Sedan, hatchback, SUV, pickup, minivan, coupe, and a delivery truck that is never parked.
    Make { long: 4.6, wide: 1.82, hood: 0.86, trunk: 0.94, belt: 0.92, roof: 1.44, cabin: [-1.70, -1.05, 0.30, 1.05], load: Load::None },
    Make { long: 3.9, wide: 1.74, hood: 0.90, trunk: 0.96, belt: 0.94, roof: 1.52, cabin: [-1.86, -1.50, 0.35, 1.10], load: Load::None },
    Make { long: 4.6, wide: 1.92, hood: 1.04, trunk: 1.10, belt: 1.08, roof: 1.76, cabin: [-2.20, -1.95, 0.35, 1.05], load: Load::None },
    Make { long: 5.3, wide: 1.94, hood: 1.10, trunk: 1.06, belt: 1.12, roof: 1.82, cabin: [-0.42, -0.30, 0.80, 1.45], load: Load::Bed },
    Make { long: 4.9, wide: 1.92, hood: 1.02, trunk: 1.12, belt: 1.10, roof: 1.80, cabin: [-2.36, -2.10, 0.75, 1.75], load: Load::None },
    Make { long: 4.4, wide: 1.84, hood: 0.82, trunk: 0.90, belt: 0.86, roof: 1.30, cabin: [-1.75, -0.75, 0.10, 0.95], load: Load::None },
    Make { long: 6.6, wide: 2.10, hood: 1.20, trunk: 0.80, belt: 1.25, roof: 2.15, cabin: [1.10, 1.14, 1.90, 2.55], load: Load::Cargo },
];
/// How often each make is seen.
const COMMON: [f32; 6] = [0.27, 0.13, 0.28, 0.16, 0.09, 0.07];

const WHITE: Tint = [0.94, 0.92, 0.90];
/// Mostly the colors people really buy, and now and then one from the poster.
const PAINT: [Tint; 14] = [
    WHITE, WHITE, [0.80, 0.80, 0.83], [0.60, 0.62, 0.67], [0.42, 0.44, 0.50], [0.24, 0.24, 0.30], [0.20, 0.20, 0.26],
    [0.78, 0.20, 0.22], [0.62, 0.15, 0.24], [0.18, 0.36, 0.60], [0.40, 0.60, 0.76], [0.14, 0.52, 0.54], [0.94, 0.62, 0.22], [0.82, 0.74, 0.58],
];
const BLACK: Tint = [0.07, 0.07, 0.10];
const PANE: Tint = [0.10, 0.13, 0.17];
const LAMP: Tint = [1.0, 0.93, 0.72];
const BRAKE: Tint = [0.86, 0.13, 0.13];
const STEEL: Tint = [0.66, 0.67, 0.70];

/// A car pointing along the lot, of a make that fits on it.
pub fn car(kit: &mut Kit, l: &Lot, y: f32, seed: u32) {
    let mut r = Dice::of(seed);
    let mut roll = r.next();
    let mut make = COMMON.iter().position(|c| { roll -= c; roll < 0.0 }).unwrap_or(0);
    if MAKES[make].long > l.long + 0.05 {
        make = 1;
    }
    let paint = PAINT[(r.next() * (PAINT.len() as f32 - 0.01)) as usize];
    kit.next();
    kit.detail(|kit| draw(kit, &MAKES[make], paint, l, y));
}

fn draw(kit: &mut Kit, make: &Make, paint: Tint, l: &Lot, y: f32) {
    let p = |[u, v, h]: [f32; 3]| at(l.point(u, v), y + h);
    let face = |kit: &mut Kit, m: Mat, q: [[f32; 3]; 4], tint: Tint| kit.quad(m, q.map(p), tint);
    // The same on both sides. The corners are those of the right side, with their distance from the middle.
    let both = |kit: &mut Kit, m: Mat, q: [[f32; 3]; 4], tint: Tint| {
        face(kit, m, q.map(|[u, v, h]| [u, -v, h]), tint);
        face(kit, m, [q[1], q[0], q[3], q[2]], tint);
    };
    let (m, w, end) = (Mat::Plain, make.wide / 2.0, make.long / 2.0);
    let (sill, waist) = (0.30, 0.64);
    let dim = paint.map(|c| c * 0.80);
    // Cuts across the body, from the tail to the nose: how far along, half the width, and the height.
    let [rear, rear_top, front_top, front] = make.cabin;
    let cuts = [
        [-end, w * 0.86, make.trunk - 0.10],
        [-end + 0.22, w, make.trunk],
        [rear.max(-end + 0.25), w, if make.load == Load::Bed { make.trunk } else { make.belt }],
        [front, w, make.belt],
        [end - 0.55, w * 0.97, make.hood],
        [end, w * 0.78, make.hood - 0.20],
    ];
    for c in cuts.windows(2) {
        let ([a, wa, ha], [b, wb, hb]) = (c[0], c[1]);
        both(kit, m, [[a, wa, sill], [b, wb, sill], [b, wb, waist], [a, wa, waist]], dim);
        both(kit, m, [[a, wa, waist], [b, wb, waist], [b, wb * 0.93, hb], [a, wa * 0.93, ha]], paint);
        face(kit, m, [[a, -wa * 0.93, ha], [b, -wb * 0.93, hb], [b, wb * 0.93, hb], [a, wa * 0.93, ha]], paint);
    }
    let ([_, wt, ht], [_, wn, hn]) = (cuts[0], cuts[5]);
    for (low, high, k) in [(sill, [waist; 2], 1.0), (waist, [ht, hn], 0.93)] {
        face(kit, m, [[-end, wt, low], [-end, -wt, low], [-end, -wt * k, high[0]], [-end, wt * k, high[0]]], dim);
        face(kit, m, [[end, -wn, low], [end, wn, low], [end, wn * k, high[1]], [end, -wn * k, high[1]]], dim);
    }
    // What is under the car is dark, and so is the grille.
    let under = Lot { long: make.long - 0.7, deep: make.wide - 0.16, ..*l };
    kit.block(m, &under, y + 0.10, y + sill + 0.02, BLACK);
    face(kit, m, [[end + 0.01, -wn * 0.55, 0.42], [end + 0.01, wn * 0.55, 0.42], [end + 0.01, wn * 0.55, hn - 0.10], [end + 0.01, -wn * 0.55, hn - 0.10]], BLACK);
    for s in [-1.0f32, 1.0] {
        let (a, b) = if s < 0.0 { (-0.92, -0.58) } else { (0.58, 0.92) };
        face(kit, Mat::Light, [[end + 0.015, a * wn, hn - 0.24], [end + 0.015, b * wn, hn - 0.24], [end + 0.015, b * wn, hn - 0.07], [end + 0.015, a * wn, hn - 0.07]], LAMP);
        face(kit, Mat::Light, [[-end - 0.015, b * wt, ht - 0.30], [-end - 0.015, a * wt, ht - 0.30], [-end - 0.015, a * wt, ht - 0.10], [-end - 0.015, b * wt, ht - 0.10]], BRAKE);
    }
    face(kit, m, [[-end - 0.01, 0.26, 0.48], [-end - 0.01, -0.26, 0.48], [-end - 0.01, -0.26, 0.62], [-end - 0.01, 0.26, 0.62]], WHITE);

    // The cabin, with glass a little in from its corners.
    let (wb, wr, low, top) = (w * 0.91, w * 0.74, make.belt - 0.02, make.roof);
    let side = [[rear, wb, low], [front, wb, low], [front_top, wr, top], [rear_top, wr, top]];
    let shield = [[front, -wb, low], [front, wb, low], [front_top, wr, top], [front_top, -wr, top]];
    let back = [[rear, wb, low], [rear, -wb, low], [rear_top, -wr, top], [rear_top, wr, top]];
    both(kit, m, side, paint);
    face(kit, m, shield, paint);
    face(kit, m, back, paint);
    face(kit, m, [[rear_top, -wr, top], [front_top, -wr, top], [front_top, wr, top], [rear_top, wr, top]], paint.map(|c| (c * 1.08).min(1.0)));
    // Part of a four-cornered face, and just in front of it.
    let part = |q: [[f32; 3]; 4], a: [f32; 2], b: [f32; 2], out: [f32; 3]| {
        let mix = |p: [f32; 3], q: [f32; 3], t: f32| std::array::from_fn::<f32, 3, _>(|k| p[k] + (q[k] - p[k]) * t);
        [[a[0], b[0]], [a[1], b[0]], [a[1], b[1]], [a[0], b[1]]].map(|[s, t]| {
            let c = mix(mix(q[0], q[1], s), mix(q[3], q[2], s), t);
            std::array::from_fn(|k| c[k] + out[k])
        })
    };
    let doors: &[[f32; 2]] = if make.load == Load::Cargo || make.load == Load::Bed { &[[0.10, 0.92]] } else { &[[0.05, 0.47], [0.52, 0.94]] };
    for &d in doors {
        both(kit, Mat::Glass, part(side, d, [0.10, 0.86], [0.0, 0.02, 0.01]), PANE);
    }
    face(kit, Mat::Glass, part(shield, [0.06, 0.94], [0.06, 0.92], [0.02, 0.0, 0.015]), PANE);
    face(kit, Mat::Glass, part(back, [0.08, 0.92], [0.12, 0.90], [-0.02, 0.0, 0.015]), PANE);
    // Mirrors.
    both(kit, m, [[front - 0.32, w * 0.92, low + 0.02], [front - 0.10, w * 0.92 + 0.20, low + 0.02], [front - 0.10, w * 0.92 + 0.20, low + 0.18], [front - 0.32, w * 0.92, low + 0.18]], paint);
    both(kit, m, [[front - 0.10, w * 0.92 + 0.20, low + 0.02], [front - 0.02, w * 0.92, low + 0.02], [front - 0.02, w * 0.92, low + 0.18], [front - 0.10, w * 0.92 + 0.20, low + 0.18]], paint);
    match make.load {
        Load::None => {}
        Load::Bed => {
            let (a, b, h, v) = (-end + 0.16, rear - 0.10, make.trunk + 0.012, w * 0.78);
            face(kit, m, [[a, -v, h], [b, -v, h], [b, v, h], [a, v, h]], BLACK);
        }
        Load::Cargo => {
            let hold = Lot { at: l.point((rear - end) / 2.0, 0.0), long: end + rear - 0.15, deep: make.wide + 0.10, ..*l };
            kit.block(m, &hold, y + 0.62, y + 2.95, WHITE);
            let stripe = Lot { long: hold.long - 0.2, deep: hold.deep + 0.03, ..hold };
            kit.block(m, &stripe, y + 1.20, y + 1.55, paint);
        }
    }

    // Wheels, in dark arches.
    let axle = make.long * 0.305;
    let disc = |kit: &mut Kit, u: f32, out: f32, r: f32, parts: i32, half: bool, tint: Tint| {
        let turn = if half { std::f32::consts::PI } else { std::f32::consts::TAU } / parts as f32;
        let rim = |k: i32| [u + r * (k as f32 * turn).cos(), w + out, 0.33 + r * (k as f32 * turn).sin()];
        for k in (0..parts).step_by(2) {
            both(kit, m, [[u, w + out, 0.33], rim(k), rim(k + 1), rim(k + 2)], tint);
        }
    };
    for u in [-axle, axle] {
        disc(kit, u, 0.008, 0.43, 8, true, BLACK);
        disc(kit, u, 0.020, 0.33, 12, false, [0.12, 0.12, 0.15]);
        disc(kit, u, 0.032, 0.19, 8, false, STEEL);
        let tire = Lot { at: l.point(u, 0.0), long: 0.50, deep: make.wide - 0.05, ..*l };
        kit.block(m, &tire, y + 0.02, y + 0.30, BLACK);
    }
}

// ---- traffic -----------------------------------------------------------------

/// How many are on the road at once, around one place.
const TRAFFIC: usize = 200;
/// How far ahead drivers look, in metres.
const SIGHT: f32 = 60.0;

/// A road, whether it is driven from its last point to its first, and whether this is the lane by the
/// curb.
type Lane = (usize, bool, bool);

#[derive(Component)]
pub struct Car {
    land: Arc<Land>,
    road: usize,
    /// How far along the road, from its first point, in metres.
    along: f32,
    /// Driving from the last point to the first.
    back: bool,
    /// In the lane by the curb, where there are two each way.
    outer: bool,
    /// The speed it would like, and the one it has.
    pace: f32,
    speed: f32,
    dice: Dice,
}

impl Car {
    /// The point on the road it is passing, and where its nose points.
    fn spot(&self) -> (Vec3, Vec3) {
        let d = &self.land.drives[self.road];
        let k = d.far.partition_point(|&f| f <= self.along).clamp(1, d.far.len() - 1);
        let t = (self.along - d.far[k - 1]) / (d.far[k] - d.far[k - 1]).max(1e-3);
        let ahead = (d.line[k] - d.line[k - 1]).normalize_or(Vec3::X) * if self.back { -1.0 } else { 1.0 };
        (d.line[k - 1].lerp(d.line[k], t), ahead)
    }

    /// The lane it is in, and how far along that lane, in the direction it drives.
    fn lane(&self) -> (Lane, f32) {
        self.lane_on(self.road, self.along, self.back)
    }

    /// The same for another road. Small roads have one lane each way.
    fn lane_on(&self, road: usize, along: f32, back: bool) -> (Lane, f32) {
        ((road, back, self.outer && self.land.drives[road].main), if back { -along } else { along })
    }

    /// Where it should be, in its own lane.
    fn place(&self) -> Transform {
        let (p, ahead) = self.spot();
        let right = ahead.cross(Vec3::Y).normalize_or_zero();
        let lane = match (self.land.drives[self.road].main, self.outer) {
            (false, _) => 1.9,
            (true, false) => 1.75,
            (true, true) => 4.75,
        };
        let side = if self.land.map.drive_left { -lane } else { lane };
        let to = p + right * side;
        let (here, there) = (self.land.surface([p.x, -p.z]), self.land.surface([to.x, -to.z]));
        // On a bridge the road is level from side to side. On the ground it leans with the hill.
        if p.y - here > 0.5 {
            return Transform::from_translation(to + Vec3::Y * 0.02).with_rotation(lean(ahead, right));
        }
        let up = |q: Vec3| self.land.surface([q.x, -q.z]);
        let flat = Vec3::new(ahead.x, 0.0, ahead.z).normalize_or(Vec3::X);
        let (nose, over) = (flat * 1.5, right * 0.9);
        let ahead = Vec3::Y * (up(to + nose) - up(to - nose)) / 3.0 + flat;
        let right = Vec3::Y * (up(to + over) - up(to - over)) / 1.8 + right;
        Transform::from_translation(Vec3::new(to.x, there + (p.y - here).max(0.40) + 0.02, to.z)).with_rotation(lean(ahead, right))
    }

    /// Metres left to the end of this road.
    fn left(&self) -> f32 {
        if self.back { self.along } else { self.land.drives[self.road].far.last().unwrap_or(&0.0) - self.along }
    }

    /// The road that goes straight on where this one ends, and the point on it.
    fn next_road(&self) -> Option<(usize, usize, bool)> {
        self.land.drives[self.road].on[!self.back as usize]
    }

    /// Drive on for this many metres, choosing a way at every corner that has room for one more.
    fn go(&mut self, by: f32, room: impl Fn(&(Lane, f32)) -> bool) {
        let land = self.land.clone();
        let d = &land.drives[self.road];
        let was = self.along;
        self.along += if self.back { -by } else { by };
        let last = d.line.len() - 1;
        let passed = |k: &usize| if self.back { (self.along..was).contains(&d.far[*k]) } else { d.far[*k] > was && d.far[*k] <= self.along };
        let corners: Vec<usize> = if self.back { d.corners.iter().copied().rev().filter(passed).collect() } else { d.corners.iter().copied().filter(passed).collect() };
        for k in corners {
            let end = k == if self.back { 0 } else { last };
            // Most drive on. At the end of a road everybody turns.
            if !end && self.dice.next() > 0.07 {
                continue;
            }
            let mut ways: Vec<(usize, usize, bool)> = land.ways(self.road, k).collect();
            if ways.is_empty() {
                continue;
            }
            ways.retain(|w| room(&self.lane_on(w.0, land.drives[w.0].far[w.1], w.2)));
            if ways.is_empty() {
                if end {
                    // Somebody is in the way, so it waits.
                    (self.along, self.speed) = (was, 0.0);
                    return;
                }
                continue;
            }
            // Most go straight on, and big roads are the likelier choice.
            let on = self.next_road().filter(|_| end);
            let weight = |w: &(usize, usize, bool)| if on == Some(*w) { 60.0 } else if land.drives[w.0].main { 5.0 } else { 1.0 };
            let mut roll = self.dice.next() * ways.iter().map(weight).sum::<f32>();
            let &(road, k, back) = ways.iter().find(|w| { roll -= weight(w); roll <= 0.0 }).unwrap_or(&ways[0]);
            (self.road, self.along, self.back) = (road, land.drives[road].far[k], back);
            return;
        }
        if self.left() <= 0.0 {
            // The road ends here, at the edge of the map or in a driveway: turn around.
            self.back = !self.back;
            self.along = self.along.clamp(0.0, *d.far.last().unwrap_or(&0.0));
        }
    }
}

/// Turned so that the nose points ahead and the wheels on the right are where they should be.
fn lean(ahead: Vec3, right: Vec3) -> Quat {
    let x = ahead.normalize_or(Vec3::X);
    let z = (right - x * right.dot(x)).normalize_or(Vec3::Z);
    Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z))
}

/// Put cars on the roads, more of them near the middle.
pub fn traffic(commands: &mut Commands, meshes: &mut Assets<Mesh>, ink: &Handle<Ink>, land: &Arc<Land>, part: impl Component + Clone) {
    let mut r = Dice(4242);
    if land.drives.is_empty() {
        return;
    }
    // Cars of one kind share their shapes, so that a full road costs little more than an empty one.
    let flat = Lot::new(0.0, 0.0, 9.0, 1.8, 0.0);
    let kinds: Vec<Handle<Mesh>> = (0..28u32)
        .filter_map(|k| {
            let mut kit = Kit::default();
            if k % 14 == 9 { kit.detail(|kit| draw(kit, &MAKES[6], PAINT[7 + k as usize / 14], &flat, 0.0)) } else { car(&mut kit, &flat, 0.0, k * 37 + 5) }
            kit.mesh().map(|m| meshes.add(m))
        })
        .collect();
    let mut placed: Vec<Vec3> = Vec::new();
    for _ in 0..TRAFFIC * 40 {
        if placed.len() == TRAFFIC {
            break;
        }
        let road = (r.next() * land.drives.len() as f32) as usize;
        let d = &land.drives[road];
        let long = *d.far.last().unwrap_or(&0.0);
        let pace = if d.main { 11.0 + 5.0 * r.next() } else { 7.0 + 3.0 * r.next() };
        let car = Car { land: land.clone(), road, along: long * r.next(), back: r.next() < 0.5, outer: r.next() < 0.5, pace, speed: pace, dice: Dice((r.next() * 1e9) as u32 | 1) };
        let place = car.place();
        let p = place.translation;
        // A road is as likely as it is long and as close as it is, and side streets are quiet.
        let likely = (long / 400.0).min(1.0) * (0.15 + 0.85 * (-p.length() / 500.0).exp()) * if d.main { 1.0 } else { 0.16 };
        if r.next() > likely || placed.iter().any(|q| q.distance(p) < 9.0) {
            continue;
        }
        placed.push(p);
        let kind = kinds[(r.next() * (kinds.len() as f32 - 0.01)) as usize].clone();
        commands.spawn((Mesh3d(kind), MeshMaterial3d(ink.clone()), car, place, part.clone()));
    }
}

pub fn drive(real: Res<Real>, ground: Res<Ground>, time: Res<Time>, mut cars: Query<(Entity, &mut Car, &mut Transform)>, mut order: Local<Vec<(Lane, f32, Entity)>>) {
    let dt = time.delta_secs().min(0.1);
    if real.running && dt > 0.0 {
        step(dt, real.land.as_ref().unwrap_or(&ground.0), &mut cars, &mut order);
    }
}

/// A moment of driving, for all the cars on the map that is on screen. The others wait on theirs.
fn step(dt: f32, here: &Arc<Land>, cars: &mut Query<(Entity, &mut Car, &mut Transform)>, order: &mut Vec<(Lane, f32, Entity)>) {
    // Who is on which lane, in the order they drive.
    order.clear();
    order.extend(cars.iter().filter(|(_, c, _)| Arc::ptr_eq(&c.land, here)).map(|(e, c, _)| { let (lane, at) = c.lane(); (lane, at, e) }));
    order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
    // How far it is from a place on a lane to the next car. Of two in one place, one goes first.
    let gap = |(lane, at): (Lane, f32), me: Option<Entity>| {
        let next = order.partition_point(|o| o.0.cmp(&lane).then(o.1.total_cmp(&at)).then(me.map_or(std::cmp::Ordering::Greater, |e| o.2.cmp(&e))).is_le());
        order.get(next).filter(|o| o.0 == lane).map_or(f32::MAX, |o| o.1 - at)
    };
    for (e, mut c, mut t) in cars {
        if !Arc::ptr_eq(&c.land, here) {
            continue;
        }
        // How far the road goes on ahead, and how much of that is free. It may be cut in short pieces.
        let (mut left, mut free, mut on) = (c.left().max(0.0), gap(c.lane(), Some(e)), c.next_road());
        while let Some((road, k, back)) = on.filter(|_| left < SIGHT) {
            let d = &c.land.drives[road];
            if free > left {
                free = free.min(left + gap(c.lane_on(road, d.far[k], back), None));
            }
            left += (if back { d.far[k] } else { d.far[d.far.len() - 1] - d.far[k] }).max(0.1);
            on = d.on[!back as usize];
        }
        // It slows down for the place where the road ends or turns a corner.
        let corner = if on.is_some() { f32::MAX } else { 4.5 + 0.45 * left };
        let want = c.pace.min((free - 7.5).max(0.0) * 0.9).min(corner);
        // Brakes are stronger than engines.
        c.speed += (want - c.speed).clamp(-9.0 * dt, 3.0 * dt);
        let by = c.speed.max(0.0) * dt;
        let was = c.spot().1;
        c.go(by, |&(lane, at)| gap((lane, at - 7.0), None) > 14.0);
        if c.spot().1.dot(was) < 0.9 {
            c.speed = c.speed.min(5.0);
        }
        // Around a corner it swings over to its new lane.
        let to = c.place();
        let k = 1.0 - (-7.0 * dt).exp();
        t.translation = if t.translation.distance(to.translation) > 25.0 { to.translation } else { t.translation.lerp(to.translation, k) };
        t.rotation = t.rotation.slerp(to.rotation, k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use life_towers::site::map::SiteMap;

    /// Cars that drive for an hour stay on the map, and see more than one road.
    #[test]
    fn cars_find_their_way_around() {
        for place in ["deep-creek", "auckland-new-lynn"] {
            let land = Arc::new(Land::new(SiteMap::load(format!("{}/assets/sites/{place}", env!("CARGO_MANIFEST_DIR")).as_ref()).unwrap()));
            let mut turned = 0;
            for road in 0..land.drives.len() {
                let mut car = Car { land: land.clone(), road, along: 0.0, back: false, outer: false, pace: 12.0, speed: 12.0, dice: Dice(road as u32 * 7 + 1) };
                let mut roads = std::collections::BTreeSet::from([road]);
                for _ in 0..3600 {
                    car.go(12.0, |_| true);
                    let d = &land.drives[car.road];
                    assert!((0.0..=*d.far.last().unwrap()).contains(&car.along));
                    let p = car.place().translation;
                    assert!(p.is_finite() && p.x.abs() < land.map.half + 10.0 && p.z.abs() < land.map.half + 10.0);
                    roads.insert(car.road);
                }
                turned += (roads.len() > 3) as usize;
            }
            assert!(2 * turned > land.drives.len(), "{turned} of {} left their road", land.drives.len());
        }
    }

    #[test]
    fn a_car_leans_with_the_road() {
        for turn in 0..8 {
            let level = Quat::from_rotation_y(turn as f32);
            let (ahead, right) = (level * Vec3::X, level * Vec3::Z);
            assert!(lean(ahead, right).angle_between(level) < 1e-3);
            let up = lean(ahead + Vec3::Y * 0.2, right);
            assert!((up * Vec3::X).y > 0.19 && (up * Vec3::Y).y > 0.9 && (up * Vec3::Z).y.abs() < 1e-3);
        }
    }

    /// A car turns only into a road that has room for it, and waits at the end of its own until then.
    #[test]
    fn cars_wait_for_room() {
        let land = Arc::new(Land::new(SiteMap::load(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sites/deep-creek").as_ref()).unwrap()));
        let ends = (0..land.drives.len()).filter(|&r| land.ways(r, land.drives[r].line.len() - 1).next().is_some());
        let mut seen = 0;
        for road in ends {
            let long = *land.drives[road].far.last().unwrap();
            let mut car = Car { land: land.clone(), road, along: long - 0.1, back: false, outer: false, pace: 12.0, speed: 12.0, dice: Dice(9) };
            car.go(0.2, |_| false);
            assert!(car.road == road && car.speed == 0.0 && car.along == long - 0.1);
            car.go(0.2, |_| true);
            assert!(car.road != road || car.along < long - 3.0, "a ring leads back into itself");
            seen += 1;
        }
        assert!(seen > 20);
    }

    /// Five minutes of traffic: nobody drives into the car ahead, stands still for long, or turns around
    /// in the middle of a big road.
    #[test]
    fn traffic_flows() {
        for place in ["deep-creek", "auckland-new-lynn"] {
            let land = Arc::new(Land::new(SiteMap::load(format!("{}/assets/sites/{place}", env!("CARGO_MANIFEST_DIR")).as_ref()).unwrap()));
            let mut world = World::new();
            let mut meshes = Assets::<Mesh>::default();
            traffic(&mut world.commands(), &mut meshes, &Handle::default(), &land, Name::new("car"));
            world.flush();
            let mut order = Vec::new();
            let mut state = bevy::ecs::system::SystemState::<Query<(Entity, &mut Car, &mut Transform)>>::new(&mut world);
            let mut still = std::collections::BTreeMap::<Entity, f32>::new();
            let (mut close, mut turned, mut longest, mut far) = (0, Vec::new(), 0.0f32, 0.0);
            for _ in 0..6000 {
                let mut cars = state.get_mut(&mut world).unwrap();
                let before: Vec<(Entity, usize, bool, f32)> = cars.iter().map(|(e, c, _)| (e, c.road, c.back, c.along)).collect();
                step(0.05, &land, &mut cars, &mut order);
                let mut lanes: Vec<(Lane, f32)> = cars.iter().map(|(_, c, _)| c.lane()).collect();
                lanes.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
                close += lanes.windows(2).filter(|w| w[0].0 == w[1].0 && w[1].1 - w[0].1 < 4.0).count();
                for (e, road, back, along) in before {
                    let (_, c, _) = cars.get(e).unwrap();
                    far += c.speed * 0.05;
                    let wait = still.entry(e).or_default();
                    *wait = if c.speed < 0.3 { *wait + 0.05 } else { 0.0 };
                    longest = longest.max(*wait);
                    let p = c.spot().0;
                    if c.road == road && c.back != back && (c.along - along).abs() < 1.0 && land.drives[road].main && p.x.abs().max(p.z.abs()) < land.map.half - 40.0 {
                        turned.push(p);
                    }
                }
            }
            assert_eq!(still.len(), TRAFFIC);
            assert!(far / 300.0 / TRAFFIC as f32 > 8.0, "they get somewhere, too");
            assert!(close == 0 && turned.len() < 40 && longest < 5.0, "{turned:?}");
        }
    }

    /// Roads that meet do so at one height, so that no car jumps.
    #[test]
    fn roads_meet_at_one_height() {
        for place in ["deep-creek", "auckland-new-lynn"] {
            let land = Land::new(SiteMap::load(format!("{}/assets/sites/{place}", env!("CARGO_MANIFEST_DIR")).as_ref()).unwrap());
            for (r, d) in land.drives.iter().enumerate() {
                for &k in &d.corners {
                    for (other, j, _) in land.ways(r, k) {
                        assert!((land.drives[other].line[j].y - d.line[k].y).abs() < 0.15, "{place}: {r} and {other} at {}", d.line[k]);
                    }
                }
            }
        }
    }

    /// Every make is closed: whoever looks at it from above or from any side never sees the back of a
    /// surface.
    #[test]
    fn cars_face_outwards() {
        for (k, make) in MAKES.iter().enumerate() {
            let mut kit = Kit::default();
            draw(&mut kit, make, WHITE, &Lot::new(0.0, 0.0, 9.0, 1.8, 0.0), 0.0);
            assert_eq!(kit.backs_seen(0.06), 0, "make {k}");
        }
    }
}
