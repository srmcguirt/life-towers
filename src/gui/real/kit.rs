//! Shapes and surfaces for the real places: a mesh builder that sorts what it is given by
//! material, and the materials themselves, whose textures are computed here.

use std::collections::BTreeMap;
use std::path::Path;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, Face, TextureDimension, TextureFormat};
use life_towers::site::map::{Lot, Point};

/// What a surface is made of. `Near` and `Wide` are the aerial photos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mat {
    Near,
    Wide,
    Siding,
    Block,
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
}

pub const MATS: [Mat; 16] = [
    Mat::Near, Mat::Wide, Mat::Siding, Mat::Block, Mat::Brick, Mat::Boards, Mat::Shingle, Mat::Paving, Mat::Asphalt, Mat::Grass, Mat::Earth, Mat::Plain, Mat::Metal, Mat::Glass, Mat::Leaves, Mat::Water,
];

impl Mat {
    /// Metres covered by one repeat of the texture.
    pub fn size(self) -> f32 {
        match self {
            Mat::Brick => 2.0,
            Mat::Boards => 2.4,
            Mat::Shingle => 3.0,
            Mat::Paving => 3.2,
            Mat::Asphalt | Mat::Earth => 7.0,
            Mat::Grass => 6.0,
            _ => 1.0,
        }
    }
}

pub type Tint = [f32; 3];

/// Metres east, metres up and metres north, as Bevy sees them.
pub fn at(p: Point, up: f32) -> Vec3 {
    Vec3::new(p[0], up, -p[1])
}

#[derive(Default)]
pub struct Shape {
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    tan: Vec<[f32; 4]>,
    col: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Shape {
    pub fn vertex(&mut self, p: Vec3, n: Vec3, uv: [f32; 2], tangent: Vec3, tint: Tint) -> u32 {
        self.pos.push(p.to_array());
        self.nor.push(n.to_array());
        self.uv.push(uv);
        self.tan.push([tangent.x, tangent.y, tangent.z, 1.0]);
        // Tints are given as they look on screen; the renderer works in linear light.
        let c = Color::srgb(tint[0], tint[1], tint[2]).to_linear();
        self.col.push([c.red, c.green, c.blue, 1.0]);
        self.pos.len() as u32 - 1
    }

    pub fn triangle(&mut self, a: u32, b: u32, c: u32) {
        self.idx.extend([a, b, c]);
    }

    /// Corners counter-clockwise as seen from outside, with a texture position for each.
    pub fn quad(&mut self, p: [Vec3; 4], uv: [[f32; 2]; 4], tint: Tint) {
        let n = (p[1] - p[0]).cross(p[3] - p[0]).try_normalize().unwrap_or(Vec3::Y);
        let t = (p[1] - p[0]).normalize_or_zero();
        let v: Vec<u32> = (0..4).map(|k| self.vertex(p[k], n, uv[k], t, tint)).collect();
        self.idx.extend([v[0], v[1], v[2], v[0], v[2], v[3]]);
    }

    pub fn mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tan)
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
}

impl Kit {
    pub fn of(&mut self, m: Mat) -> &mut Shape {
        self.shapes.entry(m).or_default()
    }

    /// A flat four-cornered surface, its texture laid out in metres.
    pub fn quad(&mut self, m: Mat, p: [Vec3; 4], tint: Tint) {
        let s = m.size();
        let (w, h) = (p[0].distance(p[1]) / s, p[0].distance(p[3]) / s);
        self.of(m).quad(p, [[0.0, h], [w, h], [w, 0.0], [0.0, 0.0]], tint);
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
        let s = m.size();
        let (u0, u1, v0, v1) = (from / s, to / s, -y0 / s, -y1 / s);
        self.of(m).quad([at(p(from), y0), at(p(to), y0), at(p(to), y1), at(p(from), y1)], [[u0, v0], [u1, v0], [u1, v1], [u0, v1]], tint);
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
            let (w, h, k) = (2.0 * v, ridge - eaves, stuff.size());
            let shape = self.of(stuff);
            let tangent = (q[1] - q[0]).normalize_or_zero();
            let ids: Vec<u32> = [[0.0, 0.0], [w / k, 0.0], [w / 2.0 / k, -h / k]].iter().zip(q).map(|(&uv, p)| shape.vertex(p, n, uv, tangent, shade)).collect();
            shape.triangle(ids[0], ids[1], ids[2]);
        }
    }

    /// A tree: leaf cards round a crown, on a trunk. More cards look better close up.
    pub fn tree(&mut self, foot: Vec3, height: f32, cards: usize, seed: u32) {
        let mut r = Dice(seed.wrapping_mul(0x9e37_79b9) | 1);
        let green = [[0.40, 0.48, 0.27], [0.34, 0.44, 0.25], [0.45, 0.51, 0.29], [0.31, 0.40, 0.26], [0.50, 0.48, 0.28]][(r.next() * 4.99) as usize];
        let wide = (height * (0.26 + 0.09 * r.next())).clamp(1.0, 7.0);
        let tall = height * 0.37;
        let middle = foot + Vec3::Y * (height - tall);
        let close = cards > 10;
        if close {
            self.bar(Mat::Plain, foot - Vec3::Y * 0.3, middle, (height * 0.024).max(0.1), [0.36, 0.31, 0.26]);
        }
        // Close up, a crown is a handful of clumps with sky between them.
        let clumps: Vec<(Vec3, f32)> = if close && height > 4.0 {
            (0..8)
                .map(|k| {
                    let turn = k as f32 * 2.399_963 + 0.8 * r.next();
                    let y = 0.85 - 1.5 * (k as f32 + 0.5) / 8.0;
                    let ring = (1.0 - y * y).max(0.0).sqrt() * (0.55 + 0.2 * r.next());
                    (Vec3::new(ring * turn.cos() * wide, y * tall * 0.72, ring * turn.sin() * wide), 0.42 + 0.16 * r.next())
                })
                .collect()
        } else {
            vec![(Vec3::ZERO, 0.8)]
        };
        let leaves = self.of(Mat::Leaves);
        let total = if clumps.len() > 1 { cards * 2 } else { cards };
        for k in 0..total {
            let (clump, size) = clumps[k % clumps.len()];
            let y = 1.0 - 2.0 * r.next();
            let turn = r.next() * std::f32::consts::TAU;
            let ring = (1.0 - y * y).sqrt();
            let out = Vec3::new(ring * turn.cos(), y, ring * turn.sin());
            let c = middle + clump + Vec3::new(out.x * wide, out.y * tall * 0.8, out.z * wide) * size * 0.72;
            let half = wide * if close { 0.40 } else { 0.95 } * (0.75 + 0.5 * r.next());
            let face = (out + Vec3::new(r.next() - 0.5, r.next() - 0.2, r.next() - 0.5) * 1.4).normalize_or(Vec3::Y);
            let side = face.cross(Vec3::Y).normalize_or(Vec3::X);
            let up = side.cross(face);
            let (side, up) = (side * half, up * half);
            let whole = (clump / Vec3::new(wide, tall, wide) + out * size).normalize_or(Vec3::Y);
            let shade = 0.80 + 0.30 * (0.5 + 0.5 * whole.y) + 0.22 * (r.next() - 0.5);
            let tint = green.map(|g| g * shade);
            let light = (whole + Vec3::Y * 0.45).normalize_or(Vec3::Y);
            let v: Vec<u32> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .map(|&(a, b)| leaves.vertex(c + side * a + up * b, light, [0.5 + 0.5 * a, 0.5 - 0.5 * b], Vec3::X, tint))
                .collect();
            leaves.idx.extend([v[0], v[1], v[2], v[0], v[2], v[3]]);
        }
    }

    pub fn spawn(self, commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &Materials, mark: impl Bundle + Clone) {
        for (m, shape) in self.shapes {
            if !shape.idx.is_empty() {
                commands.spawn((Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(mats.of(m)), Transform::default(), mark.clone()));
            }
        }
    }
}

/// A small random number generator for looks only.
pub struct Dice(pub u32);

impl Dice {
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

// ---- materials ---------------------------------------------------------------

#[derive(Resource, Clone)]
pub struct Materials(BTreeMap<Mat, Handle<StandardMaterial>>);

impl Materials {
    pub fn of(&self, m: Mat) -> Handle<StandardMaterial> {
        self.0[&m].clone()
    }

    pub fn new(dir: &Path, images: &mut Assets<Image>, materials: &mut Assets<StandardMaterial>) -> Materials {
        let mut all = BTreeMap::new();
        for m in MATS {
            let mut s = StandardMaterial { perceptual_roughness: 0.92, reflectance: 0.3, ..default() };
            match m {
                Mat::Near | Mat::Wide => {
                    let file = dir.join(if m == Mat::Near { "near.jpg" } else { "wide.jpg" });
                    match image::open(&file) {
                        Ok(p) => {
                            let p = p.to_rgba8();
                            s.base_color_texture = Some(images.add(picture(p.width(), p.height(), p.into_raw(), true, false)));
                        }
                        Err(e) => {
                            eprintln!("{}: {e}", file.display());
                            s.base_color = Color::srgb(0.35, 0.40, 0.27);
                        }
                    }
                    // The photo already has the sun in it, so it is shown a little darker.
                    if s.base_color_texture.is_some() {
                        s.base_color = Color::linear_rgb(0.62, 0.62, 0.60);
                    }
                    s.perceptual_roughness = 1.0;
                    s.reflectance = 0.1;
                }
                Mat::Plain => s.perceptual_roughness = 0.75,
                Mat::Metal => {
                    s.metallic = 0.6;
                    s.perceptual_roughness = 0.4;
                }
                Mat::Glass => {
                    s.perceptual_roughness = 0.06;
                    s.reflectance = 0.75;
                }
                Mat::Water => {
                    s.base_color = Color::srgba(0.09, 0.12, 0.12, 0.82);
                    s.alpha_mode = AlphaMode::Blend;
                    s.perceptual_roughness = 0.12;
                    s.reflectance = 0.5;
                }
                Mat::Leaves => {
                    s.base_color_texture = Some(images.add(leaves()));
                    s.alpha_mode = AlphaMode::Mask(0.5);
                    s.cull_mode = None::<Face>;
                    s.perceptual_roughness = 0.85;
                }
                _ => {
                    let (color, normal) = surface(m);
                    s.base_color_texture = Some(images.add(color));
                    s.normal_map_texture = Some(images.add(normal));
                }
            }
            all.insert(m, materials.add(s));
        }
        Materials(all)
    }
}

/// An image with every smaller version of itself, so that it stays calm in the distance.
fn picture(w: u32, h: u32, data: Vec<u8>, srgb: bool, keep_alpha: bool) -> Image {
    let format = if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm };
    let mut all = data.clone();
    let (mut level, mut lw, mut lh, mut count) = (data, w as usize, h as usize, 1);
    while lw > 1 || lh > 1 {
        let (nw, nh) = ((lw / 2).max(1), (lh / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                let spots = [(2 * x, 2 * y), (2 * x + 1, 2 * y), (2 * x, 2 * y + 1), (2 * x + 1, 2 * y + 1)].map(|(a, b)| (b.min(lh - 1) * lw + a.min(lw - 1)) * 4);
                for c in 0..4 {
                    let sum: u32 = spots.iter().map(|&s| level[s + c] as u32).sum();
                    // Thin leaves would fade away as they shrink.
                    let v = if c == 3 && keep_alpha { (sum * 5 / 16).min(255) } else { sum / 4 };
                    next[(y * nw + x) * 4 + c] = v as u8;
                }
            }
        }
        all.extend_from_slice(&next);
        (level, lw, lh) = (next, nw, nh);
        count += 1;
    }
    let mut image = Image::new_fill(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, &[0; 4], format, RenderAssetUsages::RENDER_WORLD);
    image.data = Some(all);
    image.texture_descriptor.mip_level_count = count;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    image
}

fn hash(x: i32, y: i32, k: i32) -> f32 {
    let mut h = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ k.wrapping_mul(2_147_483_629u32 as i32)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

/// Smooth noise that repeats after `cells` steps.
fn noise(u: f32, v: f32, cells: i32, k: i32) -> f32 {
    let (x, y) = (u * cells as f32, v * cells as f32);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (a, b) = (x - i as f32, y - j as f32);
    let (a, b) = (a * a * (3.0 - 2.0 * a), b * b * (3.0 - 2.0 * b));
    let g = |di: i32, dj: i32| hash((i + di).rem_euclid(cells), (j + dj).rem_euclid(cells), k);
    (g(0, 0) * (1.0 - a) + g(1, 0) * a) * (1.0 - b) + (g(0, 1) * (1.0 - a) + g(1, 1) * a) * b
}

/// Colour and height of a surface at a place in its tile. Most are light grey, to be tinted.
fn stuff(m: Mat, u: f32, v: f32) -> (Tint, f32) {
    let grain = noise(u, v, 128, 1) - 0.5;
    let cloud = noise(u, v, 5, 2) - 0.5;
    let grey = |g: f32| [g, g, g];
    match m {
        Mat::Brick => {
            let row = (v * 26.0).floor();
            let x = u * 9.0 + 0.5 * (row as i32 % 2) as f32;
            let (fx, fy) = (x.fract(), (v * 26.0).fract());
            let mortar = fx < 0.045 || fy < 0.13;
            let own = hash(x.floor() as i32 % 9, row as i32, 7);
            if mortar { (grey(0.86 + 0.1 * grain), 0.0) } else { (grey(0.70 + 0.24 * own + 0.12 * grain + 0.06 * cloud), 1.0) }
        }
        Mat::Boards => {
            let x = u * 6.0;
            let batten = x.fract() < 0.14;
            (grey(if batten { 0.95 } else { 0.88 } + 0.06 * grain + 0.04 * cloud), if batten { 1.0 } else { 0.0 })
        }
        Mat::Shingle => {
            let row = (v * 16.0).floor();
            let x = u * 12.0 + 0.5 * (row as i32 % 2) as f32 + 0.2 * hash(row as i32, 0, 4);
            let own = hash((x.floor() as i32).rem_euclid(12), row as i32, 5);
            let edge = (v * 16.0).fract();
            (grey(0.62 + 0.3 * own + 0.16 * grain - if edge > 0.9 { 0.3 } else { 0.0 }), edge)
        }
        Mat::Paving => {
            let (x, y) = (u * 8.0, v * 8.0);
            let x = x + if y as i32 % 2 == 0 { 0.5 } else { 0.0 };
            let joint = x.fract() < 0.03 || y.fract() < 0.03;
            let own = hash((x.floor() as i32).rem_euclid(8), y as i32, 6);
            (grey(if joint { 0.55 } else { 0.8 + 0.14 * own + 0.06 * grain }), if joint { 0.0 } else { 1.0 })
        }
        Mat::Asphalt => (grey(0.80 + 0.22 * grain + 0.14 * cloud), 0.5 + grain),
        Mat::Grass => {
            let blade = noise(u, v, 200, 8);
            let patch = noise(u, v, 9, 9);
            ([0.33 + 0.12 * blade + 0.12 * patch, 0.39 + 0.14 * blade + 0.07 * patch, 0.22 + 0.08 * blade + 0.03 * patch], blade)
        }
        Mat::Earth => {
            let lump = noise(u, v, 24, 10);
            ([0.46 + 0.13 * lump + 0.08 * grain, 0.40 + 0.12 * lump + 0.08 * grain, 0.32 + 0.10 * lump + 0.06 * grain], lump)
        }
        Mat::Siding | Mat::Block => {
            // One window in the middle of a stretch of wall, for buildings nobody goes near.
            let house = m == Mat::Siding;
            let (l, r, t, b) = if house { (0.35, 0.65, 0.22, 0.66) } else { (0.14, 0.86, 0.20, 0.74) };
            let inside = u > l && u < r && v > t && v < b;
            let frame = !inside && u > l - 0.03 && u < r + 0.03 && v > t - 0.03 && v < b + 0.04;
            let bars = inside && ((u - 0.5).abs() < 0.008 || (v - (t + b) / 2.0).abs() < 0.010);
            if frame || bars {
                (grey(1.0), 1.0)
            } else if inside {
                let sky = 0.16 + 0.16 * (1.0 - (v - t) / (b - t)) + 0.05 * cloud;
                ([sky * 0.85, sky * 0.97, sky * 1.12], 0.0)
            } else if house {
                let lap = (v * 18.0).fract();
                (grey(0.90 - 0.13 * (lap > 0.86) as i32 as f32 + 0.05 * grain), 0.5 + 0.4 * lap)
            } else {
                (grey(0.86 + 0.10 * grain + 0.06 * cloud), 0.6)
            }
        }
        _ => (grey(1.0), 0.0),
    }
}

fn surface(m: Mat) -> (Image, Image) {
    const N: usize = 512;
    let spots: Vec<(Tint, f32)> = (0..N * N).map(|i| stuff(m, (i % N) as f32 / N as f32, (i / N) as f32 / N as f32)).collect();
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0) as u8;
    let mut color = Vec::with_capacity(N * N * 4);
    let mut normal = Vec::with_capacity(N * N * 4);
    let deep = match m {
        Mat::Grass | Mat::Earth => 1.6,
        Mat::Asphalt | Mat::Shingle => 0.8,
        _ => 1.0,
    };
    for i in 0..N * N {
        let (x, y) = (i % N, i / N);
        let h = |dx: usize, dy: usize| spots[(y + dy) % N * N + (x + dx) % N].1;
        color.extend([byte(spots[i].0[0]), byte(spots[i].0[1]), byte(spots[i].0[2]), 255]);
        let n = Vec3::new((h(N - 1, 0) - h(1, 0)) * deep * 0.5, (h(0, 1) - h(0, N - 1)) * deep * 0.5, 1.0).normalize();
        normal.extend([byte(0.5 + 0.5 * n.x), byte(0.5 + 0.5 * n.y), byte(0.5 + 0.5 * n.z), 255]);
    }
    (picture(N as u32, N as u32, color, true, false), picture(N as u32, N as u32, normal, false, false))
}

/// A spray of leaves, clear round the edges.
fn leaves() -> Image {
    const N: usize = 256;
    let mut data = vec![0u8; N * N * 4];
    for p in data.chunks_mut(4) {
        p.copy_from_slice(&[175, 175, 175, 0]);
    }
    let mut r = Dice(77);
    for _ in 0..330 {
        let (a, d) = (r.next() * std::f32::consts::TAU, r.next().powf(0.6) * 0.45);
        let (cx, cy) = (0.5 + d * a.cos(), 0.5 + d * a.sin());
        let (long, thin, turn) = (0.022 + 0.018 * r.next(), 0.010 + 0.007 * r.next(), r.next() * 3.2);
        let shade = 0.62 + 0.38 * r.next();
        let (s, c) = turn.sin_cos();
        for y in 0..N {
            for x in 0..N {
                let (dx, dy) = (x as f32 / N as f32 - cx, y as f32 / N as f32 - cy);
                if dx.abs() > 0.06 || dy.abs() > 0.06 {
                    continue;
                }
                let (p, q) = ((dx * c + dy * s) / long, (dy * c - dx * s) / thin);
                if p * p + q * q < 1.0 {
                    let v = (255.0 * shade * (1.0 - 0.18 * (q.abs() < 0.15) as i32 as f32)) as u8;
                    data[(y * N + x) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
                }
            }
        }
    }
    picture(N as u32, N as u32, data, true, true)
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
