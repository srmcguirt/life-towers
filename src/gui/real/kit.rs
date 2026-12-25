//! Shapes and surfaces for the real places, painted like the cover of a game: a mesh builder that sorts what it
//! is given by material, and the one material that colors them all. `ink.wesl` shades it and
//! `lines.wesl` adds the brush and the thin dark lines.

use std::collections::BTreeMap;

use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::fullscreen_material::FullscreenMaterial;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use life_towers::site::map::{Lot, Point};

/// What a surface is made of. It decides how bright its color prints, and what gets an outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mat {
    Land,
    Brick,
    Boards,
    Shingle,
    Paving,
    Asphalt,
    Grass,
    Earth,
    Plain,
    Metal,
    Glass,
    Leaves,
    Water,
    /// Anything that shines by itself, such as a lit window.
    Light,
}

impl Mat {
    /// What a tint is multiplied by. Painted colors are a little stronger than real ones.
    fn pop(self) -> Tint {
        match self {
            Mat::Brick => [1.25, 0.90, 0.85],
            Mat::Paving => [1.05, 0.98, 0.90],
            Mat::Asphalt => [0.95, 0.92, 1.05],
            Mat::Grass => [0.50, 0.68, 0.30],
            Mat::Earth => [0.90, 0.68, 0.46],
            Mat::Glass => [1.9, 1.9, 2.4],
            Mat::Water => [0.08, 0.52, 0.60],
            _ => [1.0; 3],
        }
    }

    /// Which marks `ink.wesl` paints on it: a few bricks, the edges of boards, the glint on glass.
    fn touch(self) -> u32 {
        match self {
            Mat::Brick => 1,
            Mat::Boards => 2,
            Mat::Shingle => 3,
            Mat::Glass => 4,
            Mat::Leaves => 5,
            Mat::Light => 6,
            Mat::Paving => 7,
            _ => 0,
        }
    }

    /// The number for this kind of ground. Lines run between two kinds, and never inside one.
    pub fn ground(self) -> f32 {
        match self {
            Mat::Land => 1.0,
            Mat::Grass => 2.0,
            Mat::Water => 3.0,
            Mat::Paving => 5.0,
            Mat::Earth => 6.0,
            // Roads, and the paint on them.
            _ => 4.0,
        }
    }
}

/// The number for the sky.
const SKY: f32 = 7.0;

/// The number for small things, which are outlined but have no lines inside.
const SMALL: u32 = 63;
/// The number just below it is for detailed things at the distance where their inner lines end.
const ENDS: u32 = SMALL - 1;
/// Sides of detailed things have the numbers from here on, so that `lines.wesl` can tell them from
/// the wall behind.
const DETAILS: u32 = 35;

/// How finely something is drawn.
#[derive(Clone, Copy, Default, PartialEq)]
enum Fine {
    /// A line wherever two of its sides meet.
    #[default]
    No,
    /// The same up close. From further away only its outline is left.
    Detail,
    /// Never more than an outline.
    Small,
}

/// Numbers below this are kinds of ground, and the rest are sides of things. All stay under 64,
/// or the alpha channel would have no room left for the distance.
const SIDES: u32 = 8;

pub type Tint = [f32; 3];

/// Metres east, metres up and metres north, as Bevy sees them.
pub fn at(p: Point, up: f32) -> Vec3 {
    Vec3::new(p[0], up, -p[1])
}

#[derive(Default)]
pub struct Shape {
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    idx: Vec<u32>,
    pop: Tint,
    touch: u32,
    thing: u32,
    fine: Fine,
    foot: Option<f32>,
}

impl Shape {
    /// The number in the alpha channel: which surface, then what `ink.wesl` does with it.
    fn alpha(&self, number: f32) -> f32 {
        let detail = if self.fine == Fine::Detail { 8 } else { 0 };
        number + ((self.touch + detail) as f32 + 0.5) / 16.0
    }

    /// A corner of a surface with a number of its own, for the outlines.
    pub fn vertex(&mut self, p: Vec3, n: Vec3, number: f32, tint: Tint) -> u32 {
        self.pos.push(p.to_array());
        self.nor.push(n.to_array());
        // Tints are given as they look on screen; the renderer works in linear light.
        // Walls are darker and more violet close to the ground, as if painted with a wash.
        let low = self.foot.filter(|_| self.fine == Fine::No && number >= SIDES as f32).map_or(0.0, |foot| (-(p.y - foot).max(0.0) / 1.7).exp());
        let c = |k: usize| (tint[k] * self.pop[k]).min(1.0) * (1.0 - low * [0.26, 0.30, 0.14][k]);
        let c = Color::srgb(c(0), c(1), c(2)).to_linear();
        self.col.push([c.red, c.green, c.blue, self.alpha(number)]);
        self.pos.len() as u32 - 1
    }

    /// The number for a flat side of the thing being drawn: each way it faces gets its own, and
    /// each color too on something that is drawn in detail.
    pub fn side(&self, n: Vec3, tint: Tint) -> f32 {
        if self.fine == Fine::Small {
            return SMALL as f32;
        }
        let way = (n * 6.0).round();
        let mix = |h: u32, v: u32| (h ^ v).wrapping_mul(0x9e37_79b9).rotate_left(13);
        let mut h = [way.x, way.y, way.z].iter().fold(self.thing.wrapping_mul(0x85eb_ca6b), |h, &v| mix(h, v as i32 as u32));
        if self.fine == Fine::Detail {
            h = tint.iter().fold(h ^ self.touch, |h, &v| mix(h, (v * 50.0) as u32));
        }
        let (low, high) = if self.fine == Fine::Detail { (DETAILS, ENDS) } else { (SIDES, DETAILS) };
        (low + (h >> 8) % (high - low)) as f32
    }

    pub fn triangle(&mut self, a: u32, b: u32, c: u32) {
        self.idx.extend([a, b, c]);
    }

    /// Corners counter-clockwise as seen from outside.
    pub fn quad(&mut self, p: [Vec3; 4], tint: Tint) {
        let n = (p[1] - p[0]).cross(p[3] - p[0]).try_normalize().unwrap_or(Vec3::Y);
        let side = self.side(n, tint);
        let v = p.map(|p| self.vertex(p, n, side, tint));
        self.idx.extend([v[0], v[1], v[2], v[0], v[2], v[3]]);
    }

    /// A ball, or an egg, drawn as one thing.
    pub fn ball(&mut self, middle: Vec3, size: Vec3, rings: u32, parts: u32, tint: Tint) {
        // One number all round, whatever way it faces.
        let number = self.side(if self.fine == Fine::No { middle } else { Vec3::Y }, tint);
        let first = self.pos.len() as u32;
        for i in 0..=rings {
            for j in 0..=parts {
                let (a, b) = (std::f32::consts::PI * i as f32 / rings as f32, std::f32::consts::TAU * j as f32 / parts as f32);
                let n = Vec3::new(a.sin() * b.cos(), a.cos(), a.sin() * b.sin());
                self.vertex(middle + n * size, n, number, tint);
            }
        }
        for i in 0..rings {
            for j in 0..parts {
                let a = first + i * (parts + 1) + j;
                self.idx.extend([a, a + 1, a + parts + 2, a, a + parts + 2, a + parts + 1]);
            }
        }
    }

    /// The inside of a ball so big that everything else fits in it.
    pub fn sky() -> Mesh {
        let mut shape = Shape { pop: [1.0; 3], ..default() };
        let size = Vec3::new(-13_000.0, 13_000.0, 13_000.0);
        shape.ball(Vec3::ZERO, size, 24, 48, [1.0; 3]);
        let number = shape.alpha(SKY);
        shape.col.iter_mut().for_each(|c| c[3] = number);
        shape.mesh()
    }

    #[cfg(test)]
    pub fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> {
        self.idx.chunks_exact(3).map(|t| [0, 1, 2].map(|k| Vec3::from(self.pos[t[k] as usize])))
    }

    pub fn is_empty(&self) -> bool {
        self.idx.is_empty()
    }

    pub fn mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_indices(Indices::U32(self.idx))
    }
}

/// Regular openings in a wall: windows, shopfronts, doors.
#[derive(Clone, Copy)]
pub struct Openings {
    pub count: usize,
    pub width: f32,
    pub sill: f32,
    pub head: f32,
    /// Panes across and up.
    pub panes: (usize, usize),
    pub frame: Tint,
}

#[derive(Default)]
pub struct Kit {
    pub shapes: BTreeMap<Mat, Shape>,
    thing: u32,
    fine: Fine,
    /// Where the walls being drawn meet the ground.
    foot: Option<f32>,
}

impl Kit {
    pub fn of(&mut self, m: Mat) -> &mut Shape {
        let shape = self.shapes.entry(m).or_insert_with(|| Shape { pop: m.pop(), touch: m.touch(), ..default() });
        (shape.thing, shape.fine, shape.foot) = (self.thing, self.fine, self.foot);
        shape
    }

    /// What is drawn from here on is something else, with an outline of its own.
    pub fn next(&mut self) {
        self.thing += 1;
        self.foot = None;
    }

    /// The same for a building that stands on the ground at this height.
    pub fn building(&mut self, foot: f32) {
        self.next();
        self.foot = Some(foot);
    }

    /// How often somebody who looks at this from above or from one of four sides, along lines this far
    /// apart, sees the back of a surface first. Backs are not drawn, so each is a hole.
    #[cfg(test)]
    pub fn backs_seen(&self, apart: f32) -> usize {
        let all: Vec<[Vec3; 3]> = self.shapes.values().flat_map(|s| s.triangles()).collect();
        let (low, high) = all.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(a, b), &p| (a.min(p), b.max(p)));
        [Vec3::NEG_Y, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].into_iter().map(|look| {
            // Seen along `look`, a point is at (a, b) on the picture.
            let (right, up) = look.any_orthonormal_pair();
            let flat: Vec<[Vec3; 3]> = all.iter().map(|t| t.map(|p| Vec3::new(p.dot(right), p.dot(up), p.dot(look)))).collect();
            let size = (high - low).length();
            let middle = (low + high) / 2.0;
            let n = (size / apart) as i32 / 2;
            let mut holes = 0;
            for i in -n..=n {
                for j in -n..=n {
                    let (a, b) = (middle.dot(right) + (i as f32 + 0.37) * apart, middle.dot(up) + (j as f32 + 0.41) * apart);
                    let first = flat.iter().filter_map(|[p, q, r]| {
                        let (e, f) = (*q - *p, *r - *p);
                        let area = e.x * f.y - e.y * f.x;
                        let (s, t) = (((a - p.x) * f.y - (b - p.y) * f.x) / area, ((b - p.y) * e.x - (a - p.x) * e.y) / area);
                        // Edge-on surfaces are never seen.
                        (area.abs() > 1e-7 && s >= 0.0 && t >= 0.0 && s + t <= 1.0).then(|| (p.z + s * e.z + t * f.z, e.cross(f).z))
                    }).min_by(|x, y| x.0.total_cmp(&y.0));
                    // Its front faces the one who looks.
                    holes += first.is_some_and(|x| x.1 > 0.0) as usize;
                }
            }
            holes
        }).sum()
    }

    /// Draws something too small for lines inside it, such as a railing.
    pub fn small(&mut self, draw: impl FnOnce(&mut Kit)) {
        self.finely(Fine::Small, draw);
    }

    /// Draws something with lines inside it that only show up close, such as a car or a window.
    pub fn detail(&mut self, draw: impl FnOnce(&mut Kit)) {
        self.finely(Fine::Detail, draw);
    }

    fn finely(&mut self, fine: Fine, draw: impl FnOnce(&mut Kit)) {
        // Nothing inside a small thing is drawn any finer.
        let before = self.fine;
        if before != Fine::Small {
            self.fine = fine;
        }
        draw(self);
        self.fine = before;
    }

    /// A flat four-cornered surface.
    pub fn quad(&mut self, m: Mat, p: [Vec3; 4], tint: Tint) {
        self.of(m).quad(p, tint);
    }

    /// A level surface with any outline.
    pub fn level(&mut self, m: Mat, ring: &[Vec3], tint: Tint, ground: bool) {
        let shape = self.of(m);
        let number = if ground { m.ground() } else { shape.side(Vec3::Y, tint) };
        let ids: Vec<u32> = ring.iter().map(|&p| shape.vertex(p, Vec3::Y, number, tint)).collect();
        for t in triangulate(&ring.iter().map(|p| [p.x, -p.z]).collect::<Vec<_>>()) {
            shape.triangle(ids[t[0]], ids[t[1]], ids[t[2]]);
        }
    }

    pub fn wall(&mut self, m: Mat, a: Point, b: Point, y0: f32, y1: f32, tint: Tint) {
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        self.wall_part(m, a, b, len, 0.0, len, y0, y1, 0.0, tint);
    }

    /// The part of a wall between two distances along it, moved outwards by `out`.
    #[allow(clippy::too_many_arguments)]
    fn wall_part(&mut self, m: Mat, a: Point, b: Point, len: f32, from: f32, to: f32, y0: f32, y1: f32, out: f32, tint: Tint) {
        if to - from < 1e-3 || y1 - y0 < 1e-3 {
            return;
        }
        let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let p = |t: f32| [a[0] + d[0] * t + d[1] * out, a[1] + d[1] * t - d[0] * out];
        self.of(m).quad([at(p(from), y0), at(p(to), y0), at(p(to), y1), at(p(from), y1)], tint);
    }

    /// A wall with windows set into it.
    #[allow(clippy::too_many_arguments)]
    pub fn windowed(&mut self, m: Mat, a: Point, b: Point, y0: f32, y1: f32, tint: Tint, o: Openings, pane: impl Fn(usize) -> (Mat, Tint)) {
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let (sill, head) = (y0 + o.sill, (y0 + o.head).min(y1));
        let step = len / o.count.max(1) as f32;
        let w = o.width.min(step - 0.1);
        self.wall_part(m, a, b, len, 0.0, len, y0, sill, 0.0, tint);
        self.wall_part(m, a, b, len, 0.0, len, head, y1, 0.0, tint);
        let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let p = |t: f32, out: f32| [a[0] + d[0] * t + d[1] * out, a[1] + d[1] * t - d[0] * out];
        let deep = -0.18;
        let mut from = 0.0;
        for k in 0..o.count {
            let (l, r) = ((k as f32 + 0.5) * step - w / 2.0, (k as f32 + 0.5) * step + w / 2.0);
            self.wall_part(m, a, b, len, from, l, sill, head, 0.0, tint);
            from = r;
            let (stuff, shade) = pane(k);
            self.wall_part(stuff, a, b, len, l, r, sill, head, deep, shade);
            // The sides of the hole.
            let q = |t: f32, out: f32, y: f32| at(p(t, out), y);
            self.quad(Mat::Plain, [q(l, 0.0, sill), q(l, deep, sill), q(l, deep, head), q(l, 0.0, head)], o.frame);
            self.quad(Mat::Plain, [q(r, deep, sill), q(r, 0.0, sill), q(r, 0.0, head), q(r, deep, head)], o.frame);
            self.quad(Mat::Plain, [q(l, 0.0, sill), q(r, 0.0, sill), q(r, deep, sill), q(l, deep, sill)], o.frame);
            self.quad(Mat::Plain, [q(l, deep, head), q(r, deep, head), q(r, 0.0, head), q(l, 0.0, head)], o.frame);
            let bar = 0.07;
            for i in 0..=o.panes.0 {
                let t = l + (w - bar) * i as f32 / o.panes.0 as f32;
                self.wall_part(Mat::Plain, a, b, len, t, t + bar, sill, head, deep + 0.05, o.frame);
            }
            for i in 0..=o.panes.1 {
                let y = sill + (head - sill - bar) * i as f32 / o.panes.1 as f32;
                self.wall_part(Mat::Plain, a, b, len, l, r, y, y + bar, deep + 0.05, o.frame);
            }
        }
        self.wall_part(m, a, b, len, from, len, sill, head, 0.0, tint);
    }

    /// A box standing on a lot.
    pub fn block(&mut self, m: Mat, lot: &Lot, y0: f32, y1: f32, tint: Tint) {
        let c = lot.corners();
        for k in 0..4 {
            self.wall(m, c[k], c[(k + 1) % 4], y0, y1, tint);
        }
        self.quad(m, [at(c[0], y1), at(c[1], y1), at(c[2], y1), at(c[3], y1)], tint);
        self.quad(m, [at(c[3], y0), at(c[2], y0), at(c[1], y0), at(c[0], y0)], tint);
    }

    /// A thin square bar from one point to another.
    pub fn bar(&mut self, m: Mat, a: Vec3, b: Vec3, thick: f32, tint: Tint) {
        let d = (b - a).normalize_or_zero();
        let side = d.cross(if d.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }).normalize_or_zero() * thick / 2.0;
        let up = side.cross(d);
        let ring = [side + up, side - up, -side - up, -side + up];
        for k in 0..4 {
            let (p, q) = (ring[k], ring[(k + 1) % 4]);
            self.quad(m, [a + p, a + q, b + q, b + p], tint);
        }
    }

    /// A gable roof over a lot, its ridge along the length.
    pub fn gable(&mut self, m: Mat, lot: &Lot, eaves: f32, ridge: f32, over: f32, tint: Tint, end: (Mat, Tint)) {
        let (u, v) = (lot.long / 2.0, lot.deep / 2.0);
        let drop = (ridge - eaves) * over / v;
        let p = |a: f32, b: f32, y: f32| at(lot.point(a, b), y);
        let (uo, vo, low) = (u + over, v + over, eaves - drop);
        self.quad(m, [p(-uo, -vo, low), p(uo, -vo, low), p(uo, 0.0, ridge), p(-uo, 0.0, ridge)], tint);
        self.quad(m, [p(uo, vo, low), p(-uo, vo, low), p(-uo, 0.0, ridge), p(uo, 0.0, ridge)], tint);
        // Undersides and edges, so that the roof has some thickness.
        let t = 0.22;
        let edge = [0.9, 0.89, 0.86];
        for (s, a) in [(1.0, -vo), (-1.0, vo)] {
            self.quad(Mat::Plain, [p(-uo * s, a, low - t), p(uo * s, a, low - t), p(uo * s, a, low), p(-uo * s, a, low)], edge);
            self.quad(Mat::Plain, [p(uo * s, a, low - t), p(-uo * s, a, low - t), p(-uo * s, 0.0, ridge - t), p(uo * s, 0.0, ridge - t)], edge);
        }
        for s in [1.0f32, -1.0] {
            for side in [1.0f32, -1.0] {
                let (a, b) = if s * side > 0.0 { ((-vo * side, low), (0.0, ridge)) } else { ((0.0, ridge), (-vo * side, low)) };
                self.quad(Mat::Plain, [p(uo * s, a.0, a.1 - t), p(uo * s, b.0, b.1 - t), p(uo * s, b.0, b.1), p(uo * s, a.0, a.1)], edge);
            }
            let (stuff, shade) = end;
            let q = [p(u * s, -v * s, eaves), p(u * s, v * s, eaves), p(u * s, 0.0, ridge)];
            let n = (q[1] - q[0]).cross(q[2] - q[0]).normalize_or_zero();
            let shape = self.of(stuff);
            let side = shape.side(n, shade);
            let ids = q.map(|p| shape.vertex(p, n, side, shade));
            shape.triangle(ids[0], ids[1], ids[2]);
        }
    }

    /// A tree: a few round clumps of leaves on a trunk, or one from far away.
    pub fn tree(&mut self, foot: Vec3, height: f32, care: Care, seed: u32) {
        if height < 3.0 && self.fine != Fine::Small {
            return self.small(|kit| kit.tree(foot, height, care, seed));
        }
        const GREENS: [Tint; 4] = [[0.16, 0.50, 0.26], [0.27, 0.56, 0.22], [0.12, 0.43, 0.25], [0.42, 0.60, 0.20]];
        const AUTUMN: Tint = [0.86, 0.45, 0.16];
        self.next();
        let mut r = Dice(seed.wrapping_mul(0x9e37_79b9) | 1);
        let tint = if r.next() < 0.02 { AUTUMN } else { GREENS[(r.next() * 3.99) as usize] };
        let wide = (height * (0.29 + 0.10 * r.next())).clamp(1.1, 7.8);
        let tall = (height * 0.34).min(wide * 1.25);
        let middle = foot + Vec3::Y * (height - height * 0.37);
        let clumps: &[[f32; 4]] = if care == Care::Far { &[[0.0, 0.0, 0.0, 1.0]] } else { &[[0.0, 0.1, 0.0, 0.86], [0.55, -0.25, 0.25, 0.6], [-0.5, -0.2, 0.35, 0.62], [0.05, -0.3, -0.58, 0.6], [0.1, 0.55, 0.05, 0.6]] };
        let (rings, parts) = match care {
            Care::Close => (8, 12),
            Care::Near => (6, 9),
            Care::Far => (4, 8),
        };
        if care != Care::Far {
            self.bar(Mat::Plain, foot - Vec3::Y * 0.3, middle, (height * 0.045).max(0.16), [0.40, 0.27, 0.22]);
        }
        let turn = Quat::from_rotation_y(r.next() * std::f32::consts::TAU);
        let leaves = self.of(Mat::Leaves);
        for &[x, y, z, size] in clumps {
            let off = turn * Vec3::new(x * wide, y * height * 0.37, z * wide);
            leaves.ball(middle + off, Vec3::new(wide, tall, wide) * size, rings, parts, tint);
        }
    }

    /// Everything drawn, as one shape: all of it is colored by the same material.
    pub fn mesh(self) -> Option<Mesh> {
        let mut all = Shape::default();
        for s in self.shapes.into_values() {
            let first = all.pos.len() as u32;
            all.pos.extend(s.pos);
            all.nor.extend(s.nor);
            all.col.extend(s.col);
            all.idx.extend(s.idx.into_iter().map(|k| first + k));
        }
        (!all.idx.is_empty()).then(|| all.mesh())
    }

    pub fn spawn(self, commands: &mut Commands, meshes: &mut Assets<Mesh>, ink: &Handle<Ink>, mark: impl Bundle + Clone) {
        if let Some(mesh) = self.mesh() {
            commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(ink.clone()), Transform::default(), mark));
        }
    }
}

/// How closely a tree will be looked at.
#[derive(Clone, Copy, PartialEq)]
pub enum Care {
    Close,
    Near,
    Far,
}

/// A small random number generator for looks only.
pub struct Dice(pub u32);

impl Dice {
    /// For one of many things with numbers in a row, which should not look alike.
    pub fn of(number: u32) -> Dice {
        let mut h = number.wrapping_add(0x9e37_79b9);
        for m in [0x85eb_ca6b, 0xc2b2_ae35] {
            h = (h ^ (h >> 15)).wrapping_mul(m);
        }
        Dice((h ^ (h >> 16)) | 1)
    }

    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Split a simple polygon, counter-clockwise, into triangles by cutting off its ears.
pub fn triangulate(ring: &[Point]) -> Vec<[usize; 3]> {
    let cross = |a: Point, b: Point, c: Point| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut left: Vec<usize> = (0..ring.len()).collect();
    if life_towers::site::map::area(ring) < 0.0 {
        left.reverse();
    }
    let mut out = Vec::new();
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (ring[left[(i + n - 1) % n]], ring[left[i]], ring[left[(i + 1) % n]]);
            cross(a, b, c) > 0.0
                && !left.iter().map(|&k| ring[k]).any(|p| p != a && p != b && p != c && cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0)
        });
        // A crossed outline has no ear: cut anywhere rather than hang.
        let i = ear.unwrap_or(0);
        if ear.is_some() {
            out.push([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
        }
        left.remove(i);
    }
    if left.len() == 3 {
        out.push([left[0], left[1], left[2]]);
    }
    out
}

// ---- the look -----------------------------------------------------------------

const SHADER: &str = "embedded://life_towers/gui/real/ink.wesl";
const LINES: &str = "embedded://life_towers/gui/real/lines.wesl";

/// The material of everything. Colors come with the shapes.
#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct Ink {
    /// From 0, a clear afternoon, to 1, the full sunset of the key art.
    #[uniform(0)]
    pub drama: f32,
}

impl Material for Ink {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

/// Put on the camera, this finishes the picture.
#[derive(Component, ExtractComponent, ShaderType, Clone, Copy)]
#[extract_app(RenderApp)]
pub struct Lines {
    /// Width of the nearest ones, in pixels of a window 900 high.
    pub wide: f32,
    /// How much stronger the colors get: 0 on the map, 1 for key art.
    pub vivid: f32,
}

impl Default for Lines {
    fn default() -> Self {
        Lines { wide: 1.0, vivid: 0.0 }
    }
}

impl FullscreenMaterial for Lines {
    fn fragment_shader() -> ShaderRef {
        LINES.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use life_towers::site::map::area;

    #[test]
    fn a_polygon_is_covered_by_its_triangles() {
        let ring = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [2.0, 1.0], [0.0, 3.0]];
        let sum: f32 = triangulate(&ring).iter().map(|t| area(&t.map(|k| ring[k]))).sum();
        assert!((sum - area(&ring)).abs() < 1e-4);
        assert_eq!(triangulate(&ring).len(), 3);
    }
}
