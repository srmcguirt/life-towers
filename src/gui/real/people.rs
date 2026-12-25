//! People: what they look like, and where they walk. Where somebody is follows from the time alone,
//! so they walk on calmly while the village around them is drawn again.

use bevy::prelude::*;
use life_towers::site::layout::SCHOOL;
use life_towers::site::map::{Lot, Point};
use life_towers::site::Site;

use super::Real;
use super::kit::{Dice, Ink, Kit, Mat, Tint, at};
use super::scene::{Land, Look, Phase};

#[derive(Clone, Copy, PartialEq)]
pub enum Pose {
    /// One of the four steps of a stride.
    Walk(usize),
    Stand,
    Sit,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Role {
    Passer,
    /// With a hard hat and a bright vest.
    Builder,
}

const DARK: Tint = [0.16, 0.16, 0.20];
const WHITE: Tint = [0.95, 0.93, 0.90];
const SKIN: [Tint; 5] = [[0.93, 0.74, 0.61], [0.82, 0.61, 0.46], [0.66, 0.45, 0.33], [0.50, 0.33, 0.24], [0.38, 0.25, 0.19]];
const HAIR: [Tint; 6] = [[0.13, 0.10, 0.11], [0.22, 0.14, 0.11], [0.38, 0.23, 0.14], [0.76, 0.56, 0.28], [0.62, 0.61, 0.62], [0.52, 0.22, 0.13]];
const TOPS: [Tint; 9] =
    [[0.92, 0.26, 0.24], [0.14, 0.48, 0.84], [0.97, 0.95, 0.90], [0.16, 0.62, 0.42], [1.0, 0.76, 0.20], [0.56, 0.32, 0.70], [0.95, 0.52, 0.40], [0.20, 0.24, 0.36], [0.42, 0.74, 0.76]];
const LEGS: [Tint; 6] = [[0.22, 0.28, 0.44], [0.33, 0.42, 0.58], [0.20, 0.19, 0.22], [0.66, 0.57, 0.44], [0.44, 0.40, 0.36], [0.86, 0.82, 0.76]];
const VEST: Tint = [1.0, 0.52, 0.10];
const HELMET: Tint = [1.0, 0.84, 0.20];

/// Somebody at the middle of the lot, facing along it. `y` is what they stand on.
pub fn person(kit: &mut Kit, l: &Lot, y: f32, seed: u32, pose: Pose, role: Role) {
    kit.next();
    kit.detail(|kit| draw(kit, l, y, seed, pose, role));
}

fn draw(kit: &mut Kit, l: &Lot, y: f32, seed: u32, pose: Pose, role: Role) {
    let mut r = Dice::of(seed);
    let mut pick = |c: &[Tint]| c[(r.next() * (c.len() as f32 - 0.01)) as usize];
    let (skin, hair, top, legs) = (pick(&SKIN), pick(&HAIR), pick(&TOPS), pick(&LEGS));
    let builder = role == Role::Builder;
    let (top, legs) = if builder { (VEST, LEGS[seed as usize % 2]) } else { (top, legs) };
    let long_hair = !builder && r.next() < 0.45;
    // What they wear below: trousers, shorts or a skirt.
    let below = if builder { 0.0 } else { r.next() };
    let (shorts, skirt) = ((0.60..0.80).contains(&below), below >= 0.80);
    let sleeves = builder || r.next() < 0.5;
    let bag = if builder { 1.0 } else { r.next() };
    let tall = 0.94 + 0.12 * r.next();

    // Ahead, to the left and up, in metres on somebody of usual height.
    let p = |u: f32, v: f32, h: f32| at(l.point(u * tall, v * tall), y + h * tall);
    // A tapered piece between two levels: middle and half sizes at the bottom, and the same at the top.
    let limb = |kit: &mut Kit, a: [f32; 3], sa: [f32; 2], b: [f32; 3], sb: [f32; 2], tint: Tint| {
        let ring = |c: [f32; 3], s: [f32; 2]| [[-1.0f32, -1.0f32], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[i, j]| p(c[0] + i * s[0], c[1] + j * s[1], c[2]));
        let (low, high) = (ring(a, sa), ring(b, sb));
        for k in 0..4 {
            let n = (k + 1) % 4;
            kit.quad(Mat::Plain, [low[k], low[n], high[n], high[k]], tint);
        }
        kit.quad(Mat::Plain, high, tint);
    };
    let ball = |kit: &mut Kit, c: [f32; 3], s: [f32; 3], tint: Tint| {
        kit.of(Mat::Plain).ball(p(c[0], c[1], c[2]), Vec3::new(s[0], s[2], s[1]) * tall, 6, 8, tint);
    };

    let sit = pose == Pose::Sit;
    // How far the left leg is ahead, and how much the body has sunk.
    let swing = match pose { Pose::Walk(k) => [1.0, 0.0, -1.0, 0.0][k % 4], _ => 0.0 };
    let lift = match pose { Pose::Walk(k) if k % 2 == 1 => 0.02, Pose::Walk(_) => -0.02, _ => 0.0 };
    let drop = if sit { -0.40 } else { lift };
    let hip = 0.90 + drop;
    let shoe = if below < 0.35 { WHITE } else { DARK };
    for s in [-1.0f32, 1.0] {
        let ahead = swing * s;
        let (knee, foot) = if sit { ([0.42, 0.10 * s, 0.48], [0.44, 0.10 * s, 0.07]) } else {
            // The leg behind is bent, and the one that passes the other is lifted.
            let up = if ahead < 0.0 { 0.08 } else { 0.0 } + if matches!(pose, Pose::Walk(k) if k % 2 == 1 && (k == 1) == (s > 0.0)) { 0.10 } else { 0.0 };
            ([0.16 * ahead + 0.05 + up * 0.8, 0.09 * s, 0.48 + drop + up * 0.3], [0.33 * ahead - up * 0.6, 0.09 * s, 0.07 + up])
        };
        let (thigh, calf) = if skirt { (skin, skin) } else if shorts { (legs, skin) } else { (legs, legs) };
        limb(kit, knee, [0.065, 0.062], [0.0, 0.085 * s, hip], [0.095, 0.085], thigh);
        limb(kit, foot, [0.05, 0.045], knee, [0.062, 0.058], calf);
        limb(kit, [foot[0] + 0.05, foot[1], foot[2] - 0.07], [0.14, 0.05], [foot[0] + 0.03, foot[1], foot[2] + 0.03], [0.09, 0.045], shoe);
    }
    if skirt {
        let (low, reach) = if sit { (hip - 0.08, 0.26) } else { (0.50 + drop, 0.17) };
        limb(kit, [if sit { 0.16 } else { 0.0 }, 0.0, low], [reach, 0.19], [0.0, 0.0, hip + 0.10], [0.11, 0.15], legs);
    }
    // Hips, chest and shoulders.
    limb(kit, [0.0, 0.0, hip - 0.05], [0.105, 0.155], [0.0, 0.0, hip + 0.10], [0.10, 0.145], if skirt { top } else { legs });
    limb(kit, [0.0, 0.0, hip + 0.08], [0.105, 0.15], [0.01, 0.0, hip + 0.40], [0.125, 0.20], top);
    limb(kit, [0.01, 0.0, hip + 0.40], [0.125, 0.20], [0.0, 0.0, hip + 0.55], [0.07, 0.10], top);
    if builder {
        limb(kit, [0.0, 0.0, hip + 0.20], [0.128, 0.182], [0.005, 0.0, hip + 0.26], [0.133, 0.192], WHITE);
    }
    let shoulder = hip + 0.49;
    for s in [-1.0f32, 1.0] {
        let back = -swing * s;
        let (elbow, hand) = if sit { ([0.10, 0.25 * s, shoulder - 0.27], [0.32, 0.16 * s, shoulder - 0.26]) } else { ([0.12 * back - 0.02, 0.245 * s, shoulder - 0.28], [0.27 * back + 0.05, 0.24 * s, shoulder - 0.52]) };
        limb(kit, elbow, [0.045, 0.042], [0.0, 0.20 * s, shoulder + 0.02], [0.062, 0.055], top);
        let cuff = if sleeves { top } else { skin };
        if sit {
            // The forearm lies on the table.
            let mid = Lot { at: l.point(0.21 * tall, 0.20 * s * tall), long: 0.26, deep: 0.08, turn: l.turn };
            kit.block(Mat::Plain, &mid, y + (shoulder - 0.32) * tall, y + (shoulder - 0.24) * tall, cuff);
        } else {
            limb(kit, hand, [0.036, 0.034], elbow, [0.044, 0.042], cuff);
            ball(kit, hand, [0.045, 0.04, 0.05], skin);
        }
    }
    // Neck, head and hair. Heads are a little large, as in a drawing.
    let head = hip + 0.73;
    limb(kit, [0.0, 0.0, hip + 0.52], [0.05, 0.05], [0.01, 0.0, head - 0.06], [0.05, 0.05], skin);
    ball(kit, [0.025, 0.0, head], [0.115, 0.10, 0.145], skin);
    if builder {
        ball(kit, [0.0, 0.0, head + 0.07], [0.145, 0.13, 0.115], HELMET);
        limb(kit, [0.05, 0.0, head + 0.045], [0.155, 0.12], [0.05, 0.0, head + 0.065], [0.15, 0.115], HELMET);
    } else {
        ball(kit, [-0.025, 0.0, head + 0.045], [0.125, 0.118, 0.135], hair);
        if long_hair {
            limb(kit, [-0.09, 0.0, head - 0.24], [0.045, 0.10], [-0.06, 0.0, head + 0.06], [0.08, 0.115], hair);
        }
    }
    if bag > 0.35 && bag < 0.52 && !sit {
        // A shopping bag.
        limb(kit, [0.05 - 0.27 * swing, -0.31, shoulder - 0.88], [0.15, 0.06], [0.05 - 0.27 * swing, -0.30, shoulder - 0.56], [0.15, 0.06], pick_bag(seed));
    } else if bag < 0.18 && !sit {
        // A backpack.
        limb(kit, [-0.18, 0.0, hip + 0.12], [0.08, 0.13], [-0.16, 0.0, hip + 0.50], [0.07, 0.12], pick_bag(seed + 1));
    }
}

fn pick_bag(seed: u32) -> Tint {
    [[0.96, 0.92, 0.84], [0.80, 0.62, 0.40], [0.90, 0.30, 0.34], [0.20, 0.40, 0.46]][seed as usize % 4]
}

/// A dog on a leash, somewhere ahead of its owner.
fn dog(kit: &mut Kit, step: usize, coat: Tint) {
    let l = |u: f32, v: f32, long: f32, deep: f32| Lot::new(u, v, long, deep, 0.0);
    kit.detail(|kit| {
        kit.block(Mat::Plain, &l(0.95, -0.30, 0.52, 0.19), 0.27, 0.50, coat);
        kit.block(Mat::Plain, &l(1.27, -0.30, 0.20, 0.16), 0.44, 0.66, coat);
        kit.block(Mat::Plain, &l(1.41, -0.30, 0.13, 0.09), 0.46, 0.55, coat.map(|c| c * 0.7));
        for (k, (u, v)) in [(0.76, -0.37), (0.76, -0.23), (1.14, -0.37), (1.14, -0.23)].into_iter().enumerate() {
            let s = if (k + step) % 2 == 0 { 0.06 } else { -0.06 };
            kit.block(Mat::Plain, &l(u + s, v, 0.07, 0.06), 0.0, 0.30, coat);
        }
        kit.bar(Mat::Plain, at([0.70, -0.30], 0.46), at([0.55, -0.30], 0.66), 0.05, coat);
    });
    kit.small(|kit| kit.bar(Mat::Plain, at([1.18, -0.30], 0.60), at([0.10, -0.27], 0.95), 0.015, DARK));
}

// ---- walking -----------------------------------------------------------------

/// Seconds that people have been walking, which stands still while the game is paused.
#[derive(Resource, Default)]
pub struct Stroll(f32);

/// The steps of everybody there is, to be shared by all who look like them.
#[derive(Resource)]
pub struct Cast {
    passers: Vec<[Handle<Mesh>; 4]>,
    builders: Vec<[Handle<Mesh>; 4]>,
}

/// Length of one step.
const STEP: f32 = 0.70;

pub fn cast(meshes: &mut Assets<Mesh>) -> Cast {
    let mut steps = |seed: u32, role: Role| {
        std::array::from_fn(|k| {
            let mut kit = Kit::default();
            person(&mut kit, &Lot::new(0.0, 0.0, 1.0, 1.0, 0.0), 0.0, seed, Pose::Walk(k), role);
            if role == Role::Passer && seed % 9 == 4 {
                dog(&mut kit, k, [[0.72, 0.50, 0.30], [0.22, 0.18, 0.18], [0.92, 0.88, 0.80]][seed as usize / 9 % 3]);
            }
            meshes.add(kit.mesh().expect("a person has a shape"))
        })
    };
    Cast { passers: (1..=28).map(|k| steps(k, Role::Passer)).collect(), builders: (1..=6).map(|k| steps(k, Role::Builder)).collect() }
}

/// Somebody walking up and down a path.
#[derive(Component)]
pub struct Walker {
    /// The path, with how far along it every point is.
    path: Vec<(Vec3, f32)>,
    start: f32,
    pace: f32,
    steps: [Handle<Mesh>; 4],
}

impl Walker {
    fn new(path: Vec<Vec3>, start: f32, pace: f32, steps: &[Handle<Mesh>; 4]) -> Option<Walker> {
        let mut far = 0.0;
        let path: Vec<(Vec3, f32)> = path.iter().enumerate().map(|(k, &p)| { far += if k > 0 { p.distance(path[k - 1]) } else { 0.0 }; (p, far) }).collect();
        (far > 1.0).then(|| Walker { path, start: 2.0 * far * start, pace, steps: steps.clone() })
    }

    fn at(&self, far: f32) -> Vec3 {
        let k = self.path.partition_point(|p| p.1 <= far).clamp(1, self.path.len() - 1);
        let (a, b) = (self.path[k - 1], self.path[k]);
        a.0.lerp(b.0, ((far - a.1) / (b.1 - a.1).max(1e-3)).clamp(0.0, 1.0))
    }

    /// Where they are after so many seconds, and which step they take.
    fn place(&self, time: f32) -> (Transform, usize) {
        let long = self.path[self.path.len() - 1].1;
        let gone = self.start + self.pace * time;
        let far = gone % (2.0 * long);
        let back = far > long;
        let here = if back { 2.0 * long - far } else { far };
        // Corners are cut a little, and nobody spins around on one foot.
        let (a, b) = (self.at((here - 0.6).max(0.0)), self.at((here + 0.6).min(long)));
        let ahead = if back { a - b } else { b - a };
        let turn = Quat::from_rotation_y((-ahead.z).atan2(ahead.x));
        (Transform::from_translation((a + b + 2.0 * self.at(here)) / 4.0).with_rotation(turn), (gone / STEP) as usize % 4)
    }
}

/// A path on the ground through these points, some way off to the right.
fn path(land: &Land, line: &[Point], side: f32, up: f32) -> Vec<Vec3> {
    let mut out = Vec::new();
    for w in line.windows(2) {
        let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let long = dx.hypot(dy).max(1e-3);
        let n = (long / 4.0).ceil() as usize;
        for k in 0..=n {
            let t = k as f32 / n as f32;
            let p = [w[0][0] + dx * t + dy / long * side, w[0][1] + dy * t - dx / long * side];
            out.push(at(p, land.surface(p) + up));
        }
    }
    out
}

fn spawn(commands: &mut Commands, ink: &Handle<Ink>, time: f32, walker: Option<Walker>, part: impl Bundle) {
    if let Some(w) = walker {
        let (place, step) = w.place(time);
        commands.spawn((Mesh3d(w.steps[step].clone()), MeshMaterial3d(ink.clone()), place, w, part));
    }
}

/// Everybody out in the village: customers on the plaza, along the shop fronts and on the sidewalks,
/// or the crew while it is being built. `warmth` is how pleasant it is there, from 0 to 1.
#[allow(clippy::too_many_arguments)]
pub fn crowd(commands: &mut Commands, cast: &Cast, ink: &Handle<Ink>, time: f32, land: &Land, site: &Site, look: &Look, warmth: f32, part: impl Bundle + Clone) {
    let ground = look.plan.layout(site);
    let mut r = Dice(99);
    r.next();
    if let Phase::Building(k) = look.phase {
        // The crew walks around whatever is going up.
        let lots: Vec<&Lot> = ground.shops.iter().chain(&ground.rows).collect();
        for n in 0..if k < 19 { 4 + 2 * lots.len() } else { 0 } {
            let l = lots[n % lots.len()];
            // Shops on a lot from the city map stand side by side, with a narrow way between them.
            let tight = site.lot.is_some() && n % lots.len() < ground.shops.len();
            let (long, deep) = (l.long + 7.0 + 4.0 * r.next(), l.deep + 7.0 + 3.0 * r.next());
            let around = Lot { long: if tight { l.long + 2.6 } else { long }, deep, ..*l }.corners();
            let from = (r.next() * 3.99) as usize;
            let line: Vec<Point> = (0..3).map(|k| around[(from + k) % 4]).collect();
            spawn(commands, ink, time, Walker::new(path(land, &line, 0.0, 0.22), r.next(), 0.9 + 0.4 * r.next(), &cast.builders[n % cast.builders.len()]), part.clone());
        }
    }
    let let_shops = look.shops.iter().filter(|s| s.is_some()).count();
    let count = match look.phase {
        Phase::Done => let_shops as f32 * 3.0 * warmth + look.sold as f32 * 0.4,
        _ if look.plaza => 24.0,
        _ => 0.0,
    } as usize;
    // Until the sidewalks are laid, visitors stay on the plaza, if there is room to walk on it.
    let (plaza, laid) = (&ground.plaza, look.progress() >= 0.55);
    let count = if laid || plaza.long > 12.0 { count } else { 0 };
    let walks: Vec<&Vec<Point>> = ground.walks.iter().filter(|w| long(w) > 12.0).collect();
    let all: f32 = walks.iter().map(|w| long(w)).sum();
    for k in 0..count {
        let roll = r.next();
        let pace = 1.0 + 0.45 * r.next();
        // Some are out with a friend, who walks on the side of the middle.
        let (start, mut side) = (r.next(), 0.9 * (r.next() - 0.5));
        let mut friend = (r.next() < 0.28).then(|| if side > 0.0 { side - 0.75 } else { side + 0.75 });
        let line = if (roll < 0.42 || !laid) && plaza.long > 12.0 {
            across(plaza, &mut r, [side, friend.unwrap_or(side)])
        } else if roll < 0.68 && !ground.shops.is_empty() && let_shops > 0 {
            // Along the shop windows, in front or behind.
            let l = &ground.shops[(r.next() * (ground.shops.len() as f32 - 0.01)) as usize];
            let way = if r.next() < 0.5 { 1.0 } else { -1.0 };
            // On a lot from the city map, cars are parked right behind the shops.
            let (v, room) = beside(l, if site.lot.is_some() { -1.0 } else { way }, &ground.stalls);
            (side, friend) = (side * room, friend.map(|f| f * room));
            let (a, b) = (0.15 + 0.35 * r.next(), 0.15 + 0.35 * r.next());
            if *l == SCHOOL {
                // There is a porch in the middle of both sides, so they stay on one side of it.
                let s = if a > 0.32 { 1.0 } else { -1.0 };
                vec![l.point(s * 8.0, v), l.point(s * l.long * (0.23 + 0.5 * b), v)]
            } else {
                vec![l.point(-l.long * a, v), l.point(l.long * b, v)]
            }
        } else {
            let mut left = r.next() * all;
            walks.iter().find(|w| { left -= long(w); left <= 0.0 }).map_or_else(Vec::new, |w| (*w).clone())
        };
        if line.len() < 2 {
            continue;
        }
        spawn(commands, ink, time, Walker::new(path(land, &line, side, 0.25), start, pace, &cast.passers[k % cast.passers.len()]), part.clone());
        if let Some(side) = friend {
            spawn(commands, ink, time, Walker::new(path(land, &line, side, 0.25), start, pace, &cast.passers[(k * 5 + 11) % cast.passers.len()]), part.clone());
        }
    }
}

fn long(line: &[Point]) -> f32 {
    line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

/// A way across the plaza that does not lead through anything, for people who walk this far to the
/// right of it.
fn across(l: &Lot, r: &mut Dice, sides: [f32; 2]) -> Vec<Point> {
    use super::scene::{PLAZA_FRIENDS, PLAZA_POSTS, PLAZA_TABLES, PLAZA_TREES};
    let mut spot = || [(l.long - 2.0) * (r.next() - 0.5), (l.deep - 2.0) * (r.next() - 0.5)];
    let clear = |a: Point, b: Point| {
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        let right = [(b[1] - a[1]) / long, (a[0] - b[0]) / long];
        sides.iter().all(|s| {
            let line = [a, b].map(|p| [p[0] + right[0] * s, p[1] + right[1] * s]);
            let away = |p: Point| life_towers::site::layout::along(p, &line);
            // A tree with its flower bed has a bench beside it.
            let trees = PLAZA_TREES.iter().all(|&u| [-6.0, 6.0].iter().all(|&v| away([u, v]) > 1.3 && away([u + 2.6, v]) > 1.3));
            away([0.0, 0.0]) > 3.6 && trees && PLAZA_TABLES.iter().all(|&p| away(p) > 1.6) && PLAZA_FRIENDS.iter().all(|&p| away(p) > 1.1) && PLAZA_POSTS.iter().all(|&p| away(p) > 0.5)
        })
    };
    let ends = (0..300).map(|_| (spot(), spot())).find(|&(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 7.0 && (l.long < 30.0 || clear(a, b)));
    ends.map_or_else(Vec::new, |(a, b)| vec![l.point(a[0], a[1]), l.point(b[0], b[1])])
}

/// How far from the middle of these shops people walk past them, and how much of the usual room
/// friends have to walk side by side. The sidewalk ends where cars are parked.
fn beside(l: &Lot, side: f32, stalls: &[Lot]) -> (f32, f32) {
    let wall = [-0.5, 0.5].map(|u| l.point(u * l.long, side * l.deep / 2.0));
    let wide = stalls.iter().flat_map(Lot::corners).map(|p| life_towers::site::layout::along(p, &wall)).fold(f32::MAX, f32::min);
    let (off, room) = if wide > 3.3 { (2.1, 1.0) } else { (wide / 2.0, ((wide / 2.0 - 0.4) / 0.75).clamp(0.0, 1.0)) };
    (side * (l.deep / 2.0 + off), room)
}

/// A few of the neighbors, out along their own streets.
pub fn neighbors(commands: &mut Commands, cast: &Cast, ink: &Handle<Ink>, time: f32, land: &Land, part: impl Bundle + Clone) {
    let mut r = Dice(717);
    let near: Vec<&Vec<Vec3>> = land.drives.iter().filter(|d| !d.main).map(|d| &d.line).filter(|l| l.iter().any(|p| p.length() < 420.0)).collect();
    for k in 0..if near.is_empty() { 0 } else { 34 } {
        let line = near[(r.next() * (near.len() as f32 - 0.01)) as usize];
        let from = (r.next() * line.len() as f32) as usize;
        // There is no sidewalk on a bridge, so they turn around before it.
        let some: Vec<Point> = line[from.min(line.len() - 2)..].iter().take(16).map(|p| ([p.x, -p.z], p.y)).take_while(|&(p, y)| y - land.surface(p) < 0.5).map(|p| p.0).collect();
        let side = if r.next() < 0.5 { 3.0 } else { -3.0 };
        spawn(commands, ink, time, Walker::new(path(land, &some, side, 0.42), r.next(), 1.0 + 0.4 * r.next(), &cast.passers[(k * 3 + 2) % cast.passers.len()]), part.clone());
    }
}

pub fn walk(real: Res<Real>, time: Res<Time>, mut stroll: ResMut<Stroll>, mut people: Query<(&Walker, &mut Transform, &mut Mesh3d)>) {
    if !real.running {
        return;
    }
    stroll.0 += time.delta_secs().min(0.1);
    for (w, mut t, mut shape) in &mut people {
        let (place, step) = w.place(stroll.0);
        // Turning around takes a moment.
        let k = 1.0 - (-6.0 * time.delta_secs().min(0.1)).exp();
        *t = Transform { rotation: t.rotation.slerp(place.rotation, k), ..place };
        if shape.0 != w.steps[step] {
            shape.0 = w.steps[step].clone();
        }
    }
}

impl Stroll {
    pub fn time(&self) -> f32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_stands_on_the_ground_and_is_about_as_tall_as_a_person() {
        for seed in 1..60 {
            for pose in [Pose::Walk(0), Pose::Walk(1), Pose::Walk(2), Pose::Walk(3), Pose::Stand, Pose::Sit] {
                for role in [Role::Passer, Role::Builder] {
                    let mut kit = Kit::default();
                    person(&mut kit, &Lot::new(0.0, 0.0, 1.0, 1.0, 0.0), 0.0, seed, pose, role);
                    assert_eq!(kit.backs_seen(0.03), 0, "{seed}");
                    let up: Vec<f32> = kit.shapes.values().flat_map(|s| s.triangles()).flatten().map(|p| p.y).collect();
                    let (low, high) = (up.iter().copied().fold(f32::MAX, f32::min), up.iter().copied().fold(f32::MIN, f32::max));
                    assert!((-0.02..0.12).contains(&low), "{low}");
                    assert!(if pose == Pose::Sit { 1.1..1.7 } else { 1.5..2.0 }.contains(&high), "{high}");
                }
            }
        }
    }

    #[test]
    fn there_is_a_way_across_every_plaza() {
        let mut r = Dice::of(5);
        for (long, deep) in [(50.0, 22.3), (62.0, 16.5)] {
            let ways = (0..200).filter(|k| across(&Lot::new(0.0, 0.0, long, deep, 0.0), &mut r, [0.4, if k % 4 == 0 { -0.35 } else { 0.4 }]).len() == 2).count();
            assert!(ways > 190, "{ways} of 200");
        }
    }

    /// Two friends side by side fit between the shops and the parked cars.
    #[test]
    fn nobody_walks_through_a_parked_car() {
        use life_towers::city::LotUse;
        use life_towers::site::Plan;
        let abroad = super::super::tests::made_up(LotUse::Shops);
        for (site, sides) in [(Site::deep_creek(), &[1.0, -1.0][..]), (Site::corner_lot(), &[1.0, -1.0]), (&abroad, &[-1.0])] {
            for buildings in 1..=3 {
                let ground = Plan { buildings, ..Plan::default() }.sensible(site).layout(site);
                for (l, side) in ground.shops.iter().filter(|l| **l != SCHOOL).flat_map(|l| sides.iter().map(move |s| (l, *s))) {
                    let (v, room) = beside(l, side, &ground.stalls);
                    // As far to the side as anybody walks.
                    let far = 0.75 * room + 0.35;
                    assert!(v.abs() - l.deep / 2.0 > far, "they walk through the wall of {}", site.name);
                    let line = [-0.5, 0.5].map(|u| l.point(u * l.long, v));
                    let near = ground.stalls.iter().flat_map(Lot::corners).map(|p| life_towers::site::layout::along(p, &line)).fold(f32::MAX, f32::min);
                    assert!(near > far, "{near} m from a parked car at {}, {buildings} buildings", site.name);
                }
            }
        }
    }

    #[test]
    fn walkers_go_up_and_down_their_path() {
        let steps = std::array::from_fn(|_| Handle::default());
        let w = Walker::new(vec![Vec3::ZERO, Vec3::X * 6.0, Vec3::new(6.0, 0.0, 8.0)], 0.0, 1.0, &steps).unwrap();
        assert_eq!(w.path[2].1, 14.0);
        for t in 0..100 {
            let (a, b) = (w.place(t as f32).0.translation, w.place(t as f32 + 0.1).0.translation);
            assert!(a.distance(b) < 0.12, "nobody jumps");
        }
        assert!(w.place(28.0).0.translation.distance(Vec3::ZERO) < 0.4);
        assert!(Walker::new(vec![Vec3::ZERO, Vec3::ZERO], 0.0, 1.0, &steps).is_none());
    }
}
