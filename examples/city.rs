//! What a city does by itself, and what a project of some size does to it.
//!
//!   cargo run --release --example city -- [city] [latitude longitude]

use life_towers::city::{City, CityData, Project};
use life_towers::live;
use life_towers::site::Site;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    live::look_in(live::HOME.as_ref());
    let data = CityData::named(a.first().map_or("chesapeake-va", |s| s)).expect("a city that comes with the game or was found");
    let at = match a.get(1..3) {
        Some([n, e]) => [n.parse().unwrap(), e.parse().unwrap()],
        _ if a.first().is_none_or(|s| *s == Site::deep_creek().city) => Site::deep_creek().at,
        _ => data.middle,
    };
    println!("{}", data.name);
    let mut c = City::new(data, 1);
    for year in 0..=30 {
        if year % 5 == 0 {
            let worst = c.places.iter().zip(&data.zones).filter(|z| z.1.inside).map(|z| z.0.queue).fold(0.0, f64::max);
            println!("year {year:2}  people {:7.0}  homes {:6.0}  jobs {:6.0}  worst road {worst:.2} times as slow  council said yes {} of {}", c.people(), c.total(|p| p.homes), c.total(|p| p.jobs), c.votes.iter().filter(|v| v.yes).count(), c.votes.len());
        }
        (0..12).for_each(|_| c.step(0.0));
    }
    println!("\nhomes  shops sq ft   customers per shop next to before: shops, cafes, clinics   cars a day   support lost");
    for (households, shops) in [(0.0, 0.0), (54.0, 0.0), (0.0, 24_000.0), (54.0, 24_000.0), (54.0, 48_000.0), (300.0, 100_000.0), (1000.0, 400_000.0)] {
        let mut c = City::new(data, 1);
        let p = c.place(data.local(at));
        c.update(p, Project { households, shops });
        (0..12).for_each(|_| c.step(0.0));
        let k = c.custom(p);
        println!("{households:5} {shops:9}   {:.3} {:.3} {:.3}   {:6.0}   {:.1}", k[0], k[3], k[5], c.around(p).cars, c.nuisance(p));
    }
}
