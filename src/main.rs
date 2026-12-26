//! Life Towers desktop app.
//!
//!   cargo run --release                           (the title screen)
//!   cargo run --release -- --seed 5               (straight to the old school site in Deep Creek, Virginia)
//!   cargo run --release -- --small                (to the empty lot next to it, with less money)
//!   cargo run --release -- --until open           (the old school, some years later)
//!   cargo run --release -- --start 1              (office towers: a career from the first kind of place)
//!   cargo run --release -- --free                 (one city, no career)
//!   cargo run --release -- --config my.toml --warmup 300 --layer rent
//!   cargo run --release -- --warmup 240 --screenshot shot.png

mod gui;

use std::path::PathBuf;

fn main() {
    let mut options = gui::Options::default();
    let mut site = gui::real::Options::default();
    // Anything that only means something among the office towers goes there.
    let mut towers = false;
    if std::env::args().len() == 1 {
        site.page = Some(gui::real::Page::Title);
    }
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| {
            args.next().unwrap_or_else(|| {
                eprintln!("{name} needs a value");
                std::process::exit(2);
            })
        };
        towers |= matches!(arg.as_str(), "--config" | "--sprites" | "--free" | "--start" | "--time" | "--buy" | "--select" | "--zoom" | "--layer" | "--speed");
        match arg.as_str() {
            "--site" => {}
            "--map" => site.map = Some(value("--map")),
            "--until" => site.until = Some(value("--until")),
            "--small" => site.small = true,
            "--second" => site.second = true,
            "--open" => site.tab = gui::real::Tab::from_name(&value("--open")),
            "--color" => site.layer = gui::real::Layer::from_name(&value("--color")),
            "--menu" => {
                let name = value("--menu");
                site.page = gui::real::Page::from_name(&name);
                if site.page.is_none() {
                    eprintln!("unknown screen {name:?}; try one of: title, place, company, plan, saved, settings, sources, paused");
                    std::process::exit(2);
                }
            }
            "--place" => site.place = true,
            "--city" => site.city = true,
            "--in" => {
                let name = value("--in");
                match life_towers::live::any(&name, &|what| eprintln!("{what}")) {
                    Ok(city) => site.town = Some(city.to_owned()),
                    Err(e) => {
                        eprintln!("{name}: {e}");
                        std::process::exit(2);
                    }
                }
            }
            "--find" => (site.city, site.find) = (true, Some(value("--find"))),
            "--lot" => site.lot = Some(value("--lot")),
            "--jobs" => site.work = true,
            "--finished" => site.preview = true,
            "--keep-school" => site.plan = Some(life_towers::site::Plan { keep_school: true, ..site.plan.unwrap_or_default() }),
            "--view" => {
                let text = value("--view");
                let parts: Vec<f32> = text.split(',').filter_map(|p| p.parse().ok()).collect();
                site.look = parts.try_into().ok();
            }
            "--config" => options.config = Some(PathBuf::from(value("--config"))),
            "--sprites" => options.sprite_dir = Some(PathBuf::from(value("--sprites"))),
            "--free" => options.free = true,
            "--seed" => options.seed = value("--seed").parse().ok(),
            "--start" => options.rung = value("--start").parse::<usize>().unwrap_or(1).saturating_sub(1),
            "--warmup" => options.warmup = value("--warmup").parse().unwrap_or(0),
            "--art" => site.art = true,
            "--screenshot" => options.screenshot = Some(PathBuf::from(value("--screenshot"))),
            "--paused" => options.paused = true,
            "--speed" => options.speed = value("--speed").parse().ok(),
            "--time" => {
                let text = value("--time");
                let parts: Vec<f32> = text.split(':').filter_map(|p| p.parse().ok()).collect();
                options.minute = parts.first().map(|h| h * 60.0 + parts.get(1).unwrap_or(&0.0));
            }
            "--buy" => {
                let text = value("--buy");
                let parts: Vec<usize> = text.split(',').filter_map(|p| p.parse().ok()).collect();
                if let [t, f] = parts[..] {
                    options.buy.push((t, f));
                }
            }
            "--select" => {
                let text = value("--select");
                let parts: Vec<usize> = text.split(',').filter_map(|p| p.parse().ok()).collect();
                if let [t, f, x] = parts[..] {
                    options.select = Some((t, f, x));
                }
            }
            "--zoom" => options.zoom = value("--zoom").parse().ok(),
            "--layer" => {
                let name = value("--layer");
                options.layer = gui::Layer::from_name(&name);
                if options.layer.is_none() {
                    eprintln!("unknown layer {name:?}; try one of: {}", gui::Layer::ALL.map(|l| format!("{l:?}").to_lowercase()).join(", "));
                    std::process::exit(2);
                }
            }
            "-h" | "--help" => {
                println!("life-towers [--seed N] [--small] [--until loan|building|open|settled|trouble] [--second] [--keep-school] [--finished] [--open TAB] [--color rent|empty|homes|paths] [--place] [--menu SCREEN] [--city] [--in CITY] [--find TOWN] [--map FOLDER] [--lot ID] [--jobs] [--view EAST,NORTH,TURN,TILT,DISTANCE] [--warmup DAYS] [--art] [--screenshot FILE.png]\nlife-towers [--start 1-4] [--seed N] [--free] [--config FILE] [--sprites DIR] [--warmup TICKS] [--layer NAME] [--zoom POINTS] [--time HH:MM] [--speed MINUTES_PER_SECOND] [--buy TOWER,FLOOR] [--select TOWER,FLOOR,SUITE] [--paused] [--screenshot FILE.png]");
                return;
            }
            other => {
                eprintln!("unknown argument {other:?} (try --help)");
                std::process::exit(2);
            }
        }
    }
    if options.screenshot.is_some() {
        options.paused = true;
    }

    if towers {
        gui::run(options);
    } else {
        gui::real::run(gui::real::Options { seed: options.seed, warmup: options.warmup as u32, screenshot: options.screenshot, ..site });
    }
}
