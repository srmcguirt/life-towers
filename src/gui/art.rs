//! Pictures: the room tiles from `assets/sprites/`, and the little people, drawn in code.
//!
//! | file              | drawn for                                       |
//! |-------------------|-------------------------------------------------|
//! | `retail.png` ...  | an office one bay wide, 32x32                   |
//! | `retail_2.png` ...| one picture across 2, 3 or 4 bays, 64 to 128x32 |
//! | `*_failing.png`   | the same office, close to going under           |
//! | `shared*.png`     | a shared workspace                              |
//! | `vacant*.png`     | an empty office                                 |
//! | `boarded.png`     | one bay where a business just failed            |
//! | `elevator.png`    | the elevator shaft, a strip 8x32                |
//!
//! The trades are `retail`, `tech`, `finance`, `cafe`, `logistics`, `health`, `consulting`
//! and `property`. A wide office with no picture of its own is put together from narrower
//! ones, and a trade with no picture at all is a block of its colour.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bevy_egui::egui::Color32;
use image::{Rgba, RgbaImage};
use life_towers::NUM_SECTORS;

use super::theme;

pub const TRADES: [&str; NUM_SECTORS] = ["retail", "tech", "finance", "cafe", "logistics", "health", "consulting", "property"];
/// Widest picture there is, in bays.
pub const WIDEST: usize = 4;
/// Art pixels per bay, and per storey.
pub const BAY: f32 = 32.0;

/// Index into [`Art::images`].
pub type Tile = usize;
/// One white pixel: tint it for a block of colour.
pub const PLAIN: Tile = 0;
/// Every kind of person, side by side.
pub const PEOPLE: Tile = 1;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Room {
    Trade { sector: usize, failing: bool },
    Shared,
    Vacant,
    Boarded,
    Elevator,
}

pub struct Art {
    pub images: Vec<RgbaImage>,
    rooms: HashMap<(Room, usize), Tile>,
    pub dir: PathBuf,
    pub problems: Vec<String>,
}

fn file_name(room: Room, bays: usize) -> String {
    let (name, end) = match room {
        Room::Trade { sector, failing } => (TRADES[sector], if failing { "_failing" } else { "" }),
        Room::Shared => ("shared", ""),
        Room::Vacant => ("vacant", ""),
        Room::Boarded => ("boarded", ""),
        Room::Elevator => ("elevator", ""),
    };
    if bays > 1 { format!("{name}_{bays}{end}.png") } else { format!("{name}{end}.png") }
}

/// Every picture the game looks for.
fn wanted() -> Vec<(Room, usize)> {
    let mut out: Vec<(Room, usize)> = vec![(Room::Boarded, 1), (Room::Elevator, 1)];
    for bays in 1..=WIDEST {
        out.extend([(Room::Shared, bays), (Room::Vacant, bays)]);
        for sector in 0..NUM_SECTORS {
            out.extend([false, true].map(|failing| (Room::Trade { sector, failing }, bays)));
        }
    }
    out
}

impl Art {
    pub fn load(dir: &Path) -> Art {
        let mut art = Art {
            images: vec![RgbaImage::from_pixel(1, 1, Rgba([255; 4])), people_sheet()],
            rooms: HashMap::new(),
            dir: dir.to_path_buf(),
            problems: Vec::new(),
        };
        for (room, bays) in wanted() {
            let name = file_name(room, bays);
            let path = dir.join(&name);
            if !path.exists() {
                continue;
            }
            match image::open(&path) {
                Ok(img) => {
                    art.rooms.insert((room, bays), art.images.len());
                    art.images.push(img.to_rgba8());
                }
                Err(e) => art.problems.push(format!("{name}: {e}")),
            }
        }
        art
    }

    pub fn loaded(&self) -> usize {
        self.rooms.len()
    }

    pub fn total() -> usize {
        wanted().len()
    }

    pub fn tile(&self, room: Room, bays: usize) -> Option<Tile> {
        self.rooms.get(&(room, bays)).copied()
    }

    /// The pictures that fill an office of `bays` bays, left to right, as `(tile, bays)`.
    /// One picture if there is one that wide. Empty if there is nothing to show.
    pub fn furnish(&self, room: Room, bays: usize) -> Vec<(Tile, usize)> {
        let mut out = Vec::new();
        let mut left = bays;
        while left > 0 {
            let Some((tile, n)) = (1..=left.min(WIDEST)).rev().find_map(|n| self.tile(room, n).map(|t| (t, n))) else {
                return match room {
                    Room::Trade { sector, failing: true } => self.furnish(Room::Trade { sector, failing: false }, bays),
                    Room::Boarded => self.furnish(Room::Vacant, bays),
                    _ => Vec::new(),
                };
            };
            out.push((tile, n));
            left -= n;
        }
        out
    }
}

// ---- people ------------------------------------------------------------------

pub const PERSON_W: u32 = 8;
pub const PERSON_H: u32 = 13;
const SKIN: [[u8; 3]; 5] = [[0xf3, 0xd0, 0xb0], [0xdb, 0xa8, 0x7c], [0xb0, 0x7c, 0x54], [0x84, 0x57, 0x3a], [0x5a, 0x3b, 0x2a]];
const HAIR: [[u8; 3]; 4] = [[0x2a, 0x20, 0x1c], [0x5c, 0x3a, 0x20], [0xc2, 0x94, 0x4e], [0x8c, 0x8c, 0x90]];
const TROUSERS: [[u8; 3]; 2] = [[0x2c, 0x34, 0x4c], [0x54, 0x48, 0x40]];
/// Staff wear their trade's colour; then workspace guests, customers, customers with a bag.
const OUTFITS: usize = NUM_SECTORS + 3;
/// Standing, and two steps of a walk.
const POSES: usize = 3;
const COLUMNS: usize = SKIN.len() * HAIR.len() * TROUSERS.len();

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Outfit {
    Staff(usize),
    Guest,
    Customer { bag: bool },
}

/// Where on the sheet somebody is, in pixels: left, top. `look` is fixed for a person.
pub fn person_at(look: u32, outfit: Outfit, pose: usize) -> (u32, u32) {
    let skin = (look >> 4) as usize % SKIN.len();
    let hair = (look >> 7) as usize % HAIR.len();
    let trousers = (look >> 3) as usize % TROUSERS.len();
    let outfit = match outfit {
        Outfit::Staff(sector) => sector,
        Outfit::Guest => NUM_SECTORS,
        Outfit::Customer { bag } => NUM_SECTORS + 1 + bag as usize,
    };
    let column = (skin * HAIR.len() + hair) * TROUSERS.len() + trousers;
    (column as u32 * PERSON_W, (outfit * POSES + pose % POSES) as u32 * PERSON_H)
}

fn people_sheet() -> RgbaImage {
    let mut sheet = RgbaImage::new(COLUMNS as u32 * PERSON_W, (OUTFITS * POSES) as u32 * PERSON_H);
    let rgb = |c: Color32| [c.r(), c.g(), c.b()];
    for column in 0..COLUMNS {
        let trousers = TROUSERS[column % TROUSERS.len()];
        let hair = HAIR[column / TROUSERS.len() % HAIR.len()];
        let skin = SKIN[column / TROUSERS.len() / HAIR.len()];
        for outfit in 0..OUTFITS {
            let shirt = match outfit {
                k if k < NUM_SECTORS => rgb(theme::SECTOR_COLORS[k]),
                NUM_SECTORS => rgb(theme::MINE),
                _ => [0xd6, 0xd8, 0xde],
            };
            let shade = shirt.map(|v| (v as f32 * 0.72) as u8);
            for pose in 0..POSES {
                let (x0, y0) = (column as u32 * PERSON_W, (outfit * POSES + pose) as u32 * PERSON_H);
                let mut block = |x: u32, y: u32, w: u32, h: u32, c: [u8; 3]| {
                    for (dx, dy) in (0..w).flat_map(|dx| (0..h).map(move |dy| (dx, dy))) {
                        sheet.put_pixel(x0 + x + dx, y0 + y + dy, Rgba([c[0], c[1], c[2], 255]));
                    }
                };
                block(2, 1, 4, 2, hair);
                block(2, 3, 1, 1, hair);
                block(3, 3, 3, 1, skin);
                block(2, 4, 4, 1, skin);
                block(2, 5, 4, 4, shirt);
                block(2, 5, 1, 3, shade);
                // Legs: together, then one or the other lifted.
                block(2, 9, 2, if pose == 1 { 2 } else { 3 }, trousers);
                block(4, 9, 2, if pose == 2 { 2 } else { 3 }, trousers.map(|v| v.saturating_sub(12)));
                if outfit == OUTFITS - 1 {
                    block(6, 7, 1, 3, [0xc8, 0x8c, 0x50]);
                }
                // A dark edge keeps people readable against any room.
                let filled = |x: i64, y: i64, s: &RgbaImage| {
                    (0..PERSON_W as i64).contains(&x) && (0..PERSON_H as i64).contains(&y) && s.get_pixel(x0 + x as u32, y0 + y as u32)[3] == 255
                };
                let edge: Vec<(u32, u32)> = (0..PERSON_W)
                    .flat_map(|x| (0..PERSON_H).map(move |y| (x, y)))
                    .filter(|&(x, y)| {
                        let (x, y) = (x as i64, y as i64);
                        !filled(x, y, &sheet) && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| filled(x + dx, y + dy, &sheet))
                    })
                    .collect();
                for (x, y) in edge {
                    sheet.put_pixel(x0 + x, y0 + y, Rgba([0x16, 0x14, 0x1a, 200]));
                }
            }
        }
    }
    sheet
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pictures that ship with the game: all there, all the right shape.
    #[test]
    fn every_office_size_has_one_picture() {
        let art = Art::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/sprites"));
        assert!(art.problems.is_empty(), "{:?}", art.problems);
        assert_eq!(art.loaded(), Art::total());
        for (room, bays) in wanted() {
            let tile = art.tile(room, bays).unwrap();
            let want = if room == Room::Elevator { (8, 32) } else { (32 * bays as u32, 32) };
            assert_eq!(art.images[tile].dimensions(), want, "{room:?} {bays}");
            assert_eq!(art.furnish(room, bays), [(tile, bays)]);
        }
        let wide = art.furnish(Room::Vacant, 7);
        assert_eq!(wide.iter().map(|p| p.1).collect::<Vec<_>>(), [4, 3]);
        assert!(Art::load(Path::new("no-such-folder")).furnish(Room::Shared, 2).is_empty());
    }
}
