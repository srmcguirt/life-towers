//! The city as Bevy draws it: a list of tinted pictures, worked out afresh every frame from
//! the state of the simulation, and copied onto a pool of sprites.
//!
//! One bay is [`BAY`] units wide and one storey as high, so an art pixel is one unit. The
//! left edge of the first tower is at x = 0 and its lobby stands on y = 0.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_egui::egui::{self, Color32};
use life_towers::people::{self, Doing, SHAFT, STREET};
use life_towers::{Fit, Health, Owner, TowerWorld};

use super::Game;
use super::art::{self, Art, BAY, Outfit, PEOPLE, PERSON_H, PERSON_W, PLAIN, Room, Tile};
use super::map::{GAP, Layer, View};
use super::theme;

/// A tinted picture, from its bottom left corner.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Quad {
    pub tile: Tile,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub z: f32,
    pub tint: Color32,
    pub flip: bool,
    /// Part of the picture to show, in pixels from its top left corner.
    pub part: Option<(u32, u32)>,
}

const WALL: Color32 = Color32::from_rgb(0x12, 0x13, 0x17);
const FACADE: Color32 = Color32::from_rgb(0x34, 0x37, 0x40);
const ROOF: Color32 = Color32::from_rgb(0x5a, 0x5e, 0x6a);

/// How light it is outside, from 0 at night to 1 by day.
fn daylight(minute: f32) -> f32 {
    let ramp = |t: f32| t.clamp(0.0, 1.0);
    ramp((minute - 330.0) / 120.0).min(ramp((1200.0 - minute) / 120.0))
}

/// The sky at a time of day. At speed there is no day or night, only a neutral dusk.
pub fn sky(minute: f32, lively: bool) -> Color32 {
    const NIGHT: Color32 = Color32::from_rgb(0x0c, 0x0f, 0x18);
    const DUSK: Color32 = Color32::from_rgb(0x3b, 0x2b, 0x3a);
    const DAY: Color32 = Color32::from_rgb(0x2b, 0x43, 0x5c);
    if !lively {
        return Color32::from_rgb(0x16, 0x1b, 0x25);
    }
    let l = daylight(minute);
    if l < 0.5 { theme::lerp(NIGHT, DUSK, 2.0 * l) } else { theme::lerp(DUSK, DAY, 2.0 * l - 1.0) }
}

/// Everything to draw, back to front within each kind.
pub fn paint(world: &TowerWorld, view: &mut View, art: &Art, minute: f32, lively: bool) -> Vec<Quad> {
    let (nt, nf, nsu) = (world.num_towers, world.floors, world.suites_per_floor);
    let mut out: Vec<Quad> = Vec::with_capacity(3 * world.total_suites());
    let mut put = |tile: Tile, x: f32, y: f32, w: f32, h: f32, z: f32, tint: Color32| {
        // Pictures at the same depth are drawn together, so give each kind its own.
        out.push(Quad { tile, x, y, w, h, z: z + tile as f32 * 1e-3, tint, flip: false, part: None });
    };
    let cell = view.cell.max(1.0);
    // One point on screen, in units.
    let point = BAY / cell;
    let tenants = view.layer == Layer::Sector;
    let pictures = view.use_sprites && tenants && cell >= 10.0;
    let core = world.cfg.elevator_column();
    let left_of = |t: usize| t as f32 * (nsu as f32 + GAP) * BAY;
    let width = nsu as f32 * BAY;

    // The street.
    let whole = left_of(nt - 1) + width;
    put(PLAIN, -4.0 * BAY, -0.5 * BAY, whole + 8.0 * BAY, 0.5 * BAY, 0.1, theme::PAVEMENT);
    put(PLAIN, -4.0 * BAY, -40.0 * BAY, whole + 8.0 * BAY, 39.5 * BAY, 0.1, theme::lerp(theme::PAVEMENT, theme::SURFACE, 0.7));

    // Lights go out in the evening.
    let lights = if lively { 0.55 + 0.45 * ((minute - 435.0) / 30.0).min((1125.0 - minute) / 30.0).clamp(0.0, 1.0) } else { 1.0 };

    for t in 0..nt {
        let left = left_of(t);
        let built = (0..nf).rev().find(|&f| world.floor_built[t * nf + f] > 0).map_or(0, |f| f + 1);
        let top = built as f32 * BAY;
        put(PLAIN, left - 3.0, 0.0, width + 6.0, top + 2.0, 0.2, FACADE);
        put(PLAIN, left - 5.0, top + 2.0, width + 10.0, 3.0, 0.3, ROOF);
        put(PLAIN, left + core as f32 * BAY - 4.0, top + 5.0, 18.0, 10.0, 0.3, FACADE);

        for f in 0..nf {
            let y = f as f32 * BAY;
            let slot = t * nf + f;
            let mut x = 0;
            while x < nsu {
                let idx = world.idx(t, f, x);
                let at_x = left + x as f32 * BAY;
                if !world.suite_built[idx] {
                    if view.wants_to_build() && world.can_build(idx).is_ok() {
                        put(PLAIN, at_x + 1.0, y + 1.0, BAY - 2.0, BAY - 2.0, 0.5, Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 38));
                    }
                    x += 1;
                    continue;
                }
                let bays = world.bays_of(idx).max(1);
                let w = bays as f32 * BAY;
                let firm = world.business_at(idx);
                let health = firm.map_or(Health::Sound, |i| world.health(i));
                let run_down = health >= Health::Struggling;
                if tenants {
                    let room = match firm {
                        Some(i) => Room::Trade { sector: world.pop.sector[i].idx(), failing: run_down },
                        None if world.property.works[idx] > 0 => Room::Vacant,
                        None if world.property.fit[idx] == Fit::Shared => Room::Shared,
                        None if world.stigma[idx] > 0.3 => Room::Boarded,
                        None => Room::Vacant,
                    };
                    let in_use = firm.is_some() || room == Room::Shared;
                    // Lights dim as things get worse, and flicker at the end.
                    let mut light = match health {
                        Health::Sound => 1.0,
                        Health::Slipping => 0.82,
                        Health::Struggling => 0.85,
                        Health::Failing => 0.72,
                    } * if in_use { lights } else { 0.6 + 0.4 * lights };
                    if health == Health::Failing && lively && (minute * 0.9 + idx as f32 * 0.7).sin() > 0.75 {
                        light *= 0.55;
                    }
                    if firm.is_some_and(|i| !world.pop.is_trading(i)) || world.property.works[idx] > 0 {
                        light *= 0.55;
                    }
                    let pieces = if pictures { art.furnish(room, bays) } else { Vec::new() };
                    if pieces.is_empty() {
                        let color = match room {
                            Room::Trade { sector, .. } => theme::lerp(theme::VACANT, theme::SECTOR_COLORS[sector], if run_down { 0.55 * light } else { light }),
                            Room::Shared => theme::SHARED,
                            _ => theme::VACANT,
                        };
                        put(PLAIN, at_x, y, w, BAY, 1.0, color);
                    } else {
                        let tint = Color32::from_gray((255.0 * light).round() as u8);
                        let mut px = at_x;
                        for (tile, n) in pieces {
                            put(tile, px, y, n as f32 * BAY, BAY, 1.0, tint);
                            px += n as f32 * BAY;
                        }
                    }
                } else {
                    // Values belong to the bay, so an office can shade from one end to the other.
                    for b in 0..bays {
                        put(PLAIN, at_x + b as f32 * BAY, y, BAY, BAY, 1.0, view.heat(world, idx + b));
                    }
                    if let Some(i) = firm.filter(|_| cell >= 9.0 && view.layer.shows_trade_chip()) {
                        // A small chip keeps tenants readable under the heat colours.
                        let side = (0.3 * BAY).max(3.0 * point);
                        put(PLAIN, at_x + 1.5 * point, y + 1.5 * point, side + 2.0 * point, side + 2.0 * point, 1.5, theme::SURFACE);
                        put(PLAIN, at_x + 2.5 * point, y + 2.5 * point, side, side, 1.6, theme::SECTOR_COLORS[world.pop.sector[i].idx()]);
                    }
                }
                // Walls stand between offices, never inside one.
                if cell >= 5.0 {
                    put(PLAIN, at_x, y, point.max(1.0), BAY, 2.0, WALL);
                }
                x += bays;
            }
            if world.floor_built[slot] == 0 {
                continue;
            }
            if cell >= 5.0 {
                put(PLAIN, left, y + BAY - point.max(1.0), width, point.max(1.0), 2.1, WALL);
            }
            if cell >= 6.0 && world.suite_built[world.idx(t, f, core)] {
                let x = left + core as f32 * BAY;
                match art.tile(Room::Elevator, 1).filter(|_| pictures) {
                    Some(tile) => put(tile, x, y, 8.0, BAY, 2.2, Color32::from_gray((255.0 * (0.5 + 0.5 * lights)) as u8)),
                    None => put(PLAIN, x, y, 4.0, BAY, 2.2, Color32::from_rgb(0xd8, 0xdc, 0xe4)),
                }
            }
            if world.property.floor_owner[slot] == Owner::Player {
                let line = (2.0 * point).max(1.0);
                for (x, y, w, h) in [(left, y, width, line), (left, y + BAY - line, width, line), (left, y, line, BAY), (left + width - line, y, line, BAY)] {
                    put(PLAIN, x, y, w, h, 3.0, theme::MINE);
                }
            }
        }
        // Single offices the player rents on somebody else's floor.
        for head in &world.property.heads {
            let at = head.office as usize;
            let (tower, f, x) = world.coords(at);
            if tower == t {
                let (x, y, w) = (left + x as f32 * BAY, f as f32 * BAY, world.bays_of(at) as f32 * BAY);
                let line = (2.0 * point).max(1.0);
                for (x, y, w, h) in [(x, y, w, line), (x, y + BAY - line, w, line), (x, y, line, BAY), (x + w - line, y, line, BAY)] {
                    put(PLAIN, x, y, w, h, 3.0, theme::MINE);
                }
            }
        }
    }

    if !(lively && view.show_people && tenants && cell >= 10.0) {
        return out;
    }
    // The street is just in front of the lobby, not a storey below it.
    let place = |tower: usize, x: f32, y: f32| (left_of(tower) + x * BAY, BAY * if y < 0.0 { y / -STREET * 0.38 } else { y } + 1.0);
    let visible = view.visible().expand(1.5);
    people::cars_at(world, minute, &mut view.cars);
    for car in &view.cars {
        let (x, y) = place(car.tower, SHAFT + core as f32, car.y);
        put(PLAIN, x - 4.0, y - 1.0, 8.0, 21.0, 4.0, theme::SURFACE);
        put(PLAIN, x - 3.0, y, 6.0, 19.0, 4.1, Color32::from_rgb(0xe8, 0xe4, 0xd4));
    }
    let first = out.len();
    people::people_at(world, minute, &mut view.crowd);
    for (k, p) in view.crowd.iter().enumerate() {
        let (x, y) = place(p.tower, p.x, p.y);
        if p.in_back || !visible.contains(egui::pos2(x / BAY, y / BAY)) {
            continue;
        }
        let outfit = if p.guest {
            Outfit::Guest
        } else if p.staff {
            Outfit::Staff(p.sector)
        } else {
            Outfit::Customer { bag: p.look & 16 == 0 }
        };
        let pose = if p.doing == Doing::Walking { 1 + ((minute * 3.0 + p.number as f32 * 0.37).fract() < 0.5) as usize } else { 0 };
        out.push(Quad {
            tile: PEOPLE,
            x: x - 0.5 * PERSON_W as f32,
            y: y - 1.0,
            w: PERSON_W as f32,
            h: PERSON_H as f32,
            z: 5.0 + k as f32 * 1e-5,
            tint: Color32::WHITE,
            flip: !p.heading_right,
            part: Some(art::person_at(p.look, outfit, pose)),
        });
    }
    view.people_drawn = out.len() - first;
    out
}

// ---- Bevy --------------------------------------------------------------------

/// The room pictures on the graphics card, and the sprites that show them.
#[derive(Resource, Default)]
pub struct Stage {
    images: Vec<Handle<Image>>,
    /// Which loading of the art these came from.
    edition: u32,
    actors: Vec<(Entity, Option<Quad>)>,
}

#[derive(Component)]
pub struct Actor;

pub fn color(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color::srgba_u8(r, g, b, a)
}

fn upload(img: &image::RgbaImage) -> Image {
    let size = Extent3d { width: img.width(), height: img.height(), depth_or_array_layers: 1 };
    let mut image = Image::new(size, TextureDimension::D2, img.as_raw().clone(), TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    // Crisp when enlarged, smooth when shrunk.
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { mag_filter: ImageFilterMode::Nearest, min_filter: ImageFilterMode::Linear, ..ImageSamplerDescriptor::nearest() });
    image
}

/// Copy the drawing list onto the sprites, touching only those that changed.
pub fn show(
    mut commands: Commands,
    mut game: ResMut<Game>,
    mut stage: ResMut<Stage>,
    mut images: ResMut<Assets<Image>>,
    mut sky_color: ResMut<ClearColor>,
    mut actors: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<Actor>>,
) {
    if stage.images.is_empty() || stage.edition != game.art_edition {
        stage.images = game.art.images.iter().map(|img| images.add(upload(img))).collect();
        stage.edition = game.art_edition;
        for actor in &mut stage.actors {
            actor.1 = None;
        }
    }
    let quads = game.paint();
    sky_color.0 = color(sky(game.minute, game.lively()));

    let Stage { images, actors: pool, .. } = &mut *stage;
    for (k, q) in quads.iter().enumerate() {
        if pool.get(k).is_some_and(|a| a.1 == Some(*q)) {
            continue;
        }
        let sprite = Sprite {
            image: images[q.tile].clone(),
            color: color(q.tint),
            flip_x: q.flip,
            custom_size: Some(Vec2::new(q.w, q.h)),
            rect: q.part.map(|(x, y)| Rect::new(x as f32, y as f32, (x + PERSON_W) as f32, (y + PERSON_H) as f32)),
            ..default()
        };
        let at = Transform::from_xyz(q.x + 0.5 * q.w, q.y + 0.5 * q.h, q.z);
        match pool.get_mut(k) {
            Some((entity, shown)) => {
                if let Ok((mut s, mut t, mut v)) = actors.get_mut(*entity) {
                    (*s, *t, *v) = (sprite, at, Visibility::Inherited);
                    *shown = Some(*q);
                }
            }
            None => pool.push((commands.spawn((Actor, sprite, at)).id(), Some(*q))),
        }
    }
    for (entity, shown) in pool.iter_mut().skip(quads.len()).filter(|a| a.1.is_some()) {
        if let Ok((_, _, mut v)) = actors.get_mut(*entity) {
            *v = Visibility::Hidden;
            *shown = None;
        }
    }
}

/// Point the camera so that the city shows through the gap between the panels.
pub fn aim(game: Res<Game>, mut camera: Single<(&mut Transform, &mut Projection), With<Camera2d>>) {
    let view = &game.view;
    let scale = BAY / view.cell.max(1.0);
    let middle = view.rect.center() - (0.5 * game.screen).to_pos2();
    camera.0.translation.x = view.centre.x * BAY - middle.x * scale;
    camera.0.translation.y = view.centre.y * BAY + middle.y * scale;
    if let Projection::Orthographic(p) = &mut *camera.1 {
        p.scale = scale;
    }
}
