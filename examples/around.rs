//! Download the surroundings of an empty lot, and say what came back.
//!
//!     cargo run --release --example around -- CITY LOT   # its number in lots.csv
use std::path::Path;
use std::time::Instant;

use life_towers::city::{City, CityData};
use life_towers::live::{self, HOME};
use life_towers::site::{Site, around};

fn main() {
    let slug = &std::env::args().nth(1).expect("the name of a city's folder, such as chesapeake-va");
    let wanted: Vec<String> = std::env::args().skip(2).collect();
    live::look_in(Path::new(HOME));
    let data = CityData::named(slug).expect("a city that comes with the game or was found");
    let lots = data.lots(&Path::new(HOME).join(slug).join("lots.csv")).unwrap_or_else(|e| panic!("{e}"));
    let city = City::new(data, 1);
    for lot in lots.iter().filter(|l| wanted.contains(&l.id)) {
        let site = match Site::on_lot(slug, &city, lot) {
            Ok(site) => site,
            Err(no) => {
                println!("{}: {no}", lot.id);
                continue;
            }
        };
        let start = Instant::now();
        match around::find(Path::new(HOME), slug, site.lot.as_ref().unwrap()) {
            Ok(m) => {
                let known = m.buildings.iter().filter(|b| b.scanned).count();
                println!("{} {}: map of {} in {:.1} s, {} buildings ({known} with a height), {} roads, {} waters, {} trees, {} places", lot.id, site.address, m.release, start.elapsed().as_secs_f32(), m.buildings.len(), m.roads.len(), m.water.len(), m.trees.len(), m.places.len());
            }
            Err(e) => println!("{}: {e}", lot.id),
        }
    }
}
