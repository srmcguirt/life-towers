//! Make a city out of live data, as the game does when the player looks for one, and show what came of it.
//!
//!   cargo run --release --example find_city -- "Boise, Idaho" [--world] [--home FOLDER]
//!
//! `--world` leaves the US census out, to see how close the sources for the rest of the world come.

use std::path::PathBuf;

use life_towers::city::{City, CityData, LotUse};
use life_towers::live::{self, names::Towns};
use life_towers::site::Site;

fn main() {
    let mut words = Vec::new();
    let (mut home, mut census) = (PathBuf::from(live::HOME), true);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--world" => census = false,
            "--home" => home = args.next().expect("a folder").into(),
            _ => words.push(a),
        }
    }
    let words = words.join(" ");
    let start = std::time::Instant::now();
    let towns = Towns::here(&home).unwrap_or_else(|e| stop(&e));
    let Some(town) = towns.look_up(&words, 1).first().map(|t| (*t).clone()) else { stop(&format!("No town is called {words}.")) };
    live::look_in(&home);
    let slug = live::find_from(&home, &town, census, &|what| eprintln!("{:6.1} s  {what}", start.elapsed().as_secs_f64())).unwrap_or_else(|e| stop(&e));
    let data = CityData::named(slug).expect("it was just found");
    let inside: Vec<_> = data.zones.iter().filter(|z| z.inside).collect();
    let sum = |f: fn(&life_towers::city::Zone) -> f64| inside.iter().map(|z| f(z)).sum::<f64>();
    println!("{} ({slug}), {:.1} s", data.name, start.elapsed().as_secs_f64());
    println!("  {} neighborhoods inside, {} around, {:.0} people, {:.0} homes, {:.0} jobs", inside.len(), data.zones.len() - inside.len(), sum(|z| z.people), sum(|z| z.homes), sum(|z| z.all_jobs));
    println!("  growing by {:.1}% (jobs) and {:.1}% (homes) a year", data.jobs_growth * 100.0, data.homes_growth * 100.0);
    if let Some(f) = live::named(slug) {
        for s in &f.about.from {
            println!("  {:28} {:8} {}", s.what, format!("{:?}", s.sure).to_lowercase(), s.from);
        }
    }
    let mut city = City::new(data, 1);
    city.lots = data.lots(&home.join(slug).join("lots.csv")).unwrap_or_else(|e| stop(&e));
    for kind in [LotUse::Shops, LotUse::Homes] {
        let mut good: Vec<Site> = city.lots.iter().filter(|l| l.used_for == kind).filter_map(|l| Site::on_lot(slug, &city, l).ok()).collect();
        good.sort_by(|a, b| a.land.price.total_cmp(&b.land.price));
        if let Some(s) = good.get(good.len() / 2) {
            println!("  {} lots for {kind:?}, a typical one costs ${:.0}: {}", good.len(), s.land.price, s.address);
        }
    }
}

fn stop(why: &str) -> ! {
    eprintln!("{why}");
    std::process::exit(1)
}
