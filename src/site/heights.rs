//! How high the ground is anywhere in the world, from the public Terrain Tiles. They join the best
//! measurements of each country: the USGS 3D Elevation Program at home, LINZ in New Zealand. The tiles
//! are pictures of 256 by 256 points, with the height of each point in its color.
//!
//! No key is needed, and nothing is sent but which tiles are wanted.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use super::overture;

const TILES: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium";
/// The size of the tiles. At 14 a point is 7 to 10 metres wide, and so are the measurements.
const ZOOM: u32 = 14;
const SIDE: usize = 256;
pub const CREDIT: &str = "heights by Mapzen from USGS and LINZ";

/// Where a place is in the tiles, counted in points from their north-west corner.
fn place([lon, lat]: [f64; 2]) -> [f64; 2] {
    let all = (SIDE << ZOOM) as f64;
    let lat = lat.to_radians();
    [(lon + 180.0) / 360.0 * all - 0.5, (1.0 - lat.tan().asinh() / PI) / 2.0 * all - 0.5]
}

fn read(picture: &[u8]) -> Result<Vec<f32>, String> {
    let p = image::load_from_memory_with_format(picture, image::ImageFormat::Png).map_err(|e| e.to_string())?.to_rgb8();
    if p.dimensions() != (SIDE as u32, SIDE as u32) {
        return Err("a tile of another size".into());
    }
    Ok(p.pixels().map(|c| c.0[0] as f32 * 256.0 + c.0[1] as f32 + c.0[2] as f32 / 256.0 - 32768.0).collect())
}

/// Metres above the sea at each of these places, given by longitude and latitude.
pub fn download(places: &[[f64; 2]]) -> Result<Vec<f32>, String> {
    let web = overture::agent();
    find(places, |x, y| overture::get(&web, &format!("{TILES}/{ZOOM}/{x}/{y}.png"), None).map(|b| b.to_vec()))
}

fn find(places: &[[f64; 2]], tile: impl Fn(usize, usize) -> Result<Vec<u8>, String> + Sync) -> Result<Vec<f32>, String> {
    let all = SIDE << ZOOM;
    let corners = |p: [f64; 2]| {
        let [x, y] = place(p);
        let (i, j) = (x.floor(), y.floor());
        // The world goes on past its edge at 180 degrees.
        let (i, j, a, b) = (i as i64, (j.max(0.0) as usize).min(all - 2), (x - i) as f32, (y - j) as f32);
        let side = |k: i64| k.rem_euclid(all as i64) as usize;
        [((side(i), j), (1.0 - a) * (1.0 - b)), ((side(i + 1), j), a * (1.0 - b)), ((side(i), j + 1), (1.0 - a) * b), ((side(i + 1), j + 1), a * b)]
    };
    let mut tiles: BTreeMap<(usize, usize), Vec<f32>> = places.iter().flat_map(|&p| corners(p)).map(|((i, j), _)| ((i / SIDE, j / SIDE), Vec::new())).collect();
    if tiles.len() > 64 {
        return Err("too much ground at once".into());
    }
    std::thread::scope(|s| {
        let work: Vec<_> = tiles.iter_mut().map(|(&(x, y), to)| { let tile = &tile; s.spawn(move || read(&tile(x, y)?).map(|h| *to = h)) }).collect();
        work.into_iter().try_for_each(|w| w.join().unwrap_or_else(|_| Err("the heights could not be read".into())))
    })?;
    Ok(places.iter().map(|&p| corners(p).iter().map(|&((i, j), much)| much * tiles[&(i / SIDE, j / SIDE)][j % SIDE * SIDE + i % SIDE]).sum()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each tile is a slope, and together they make one slope.
    #[test]
    fn heights_are_read_across_the_edges_of_tiles() {
        let tile = |x: usize, y: usize| {
            let p = image::RgbImage::from_fn(256, 256, |i, j| {
                let h = (x * SIDE + i as usize) as f64 / 64.0 - 57_000.0 + (y * SIDE + j as usize) as f64 / 128.0 + 32768.0;
                image::Rgb([(h / 256.0) as u8, (h % 256.0) as u8, (h.fract() * 256.0) as u8])
            });
            let mut out = std::io::Cursor::new(Vec::new());
            p.write_to(&mut out, image::ImageFormat::Png).unwrap();
            Ok(out.into_inner())
        };
        let places: Vec<[f64; 2]> = (0..60).map(|k| [174.68 + k as f64 * 0.0004, -36.91 + k as f64 * 0.0003]).collect();
        let got = find(&places, tile).unwrap();
        for (p, h) in places.iter().zip(got) {
            let [x, y] = place(*p);
            assert!((h as f64 - (x / 64.0 - 57_000.0 + y / 128.0)).abs() < 0.02, "{h}");
        }
        assert!(find(&places, |_, _| Ok(vec![1, 2, 3])).is_err());
        assert!(find(&places, |_, _| Err("no web".into())).is_err());
    }
}
