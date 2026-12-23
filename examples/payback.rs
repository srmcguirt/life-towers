//! Does improving property pay? The same three floors, bought on the same day in the same
//! city, with one kind of work done to their vacant offices, held for eight years.
use life_towers::{Fit, Sector, SimConfig, TowerWorld, credits};

fn main() {
    let plans = ["nothing", "renovate", "plain pairs", "tech fit-out", "tech pairs", "health pairs", "cafe kitchens", "elevator car", "rent -20%", "rent +25%"];
    for plan in plans {
        let (mut rent, mut works, mut value, mut let_share) = (0.0, 0.0, 0.0, 0.0);
        let runs = 12;
        for seed in 0..runs {
            let mut cfg = SimConfig::default();
            cfg.world.seed = 100 + seed;
            cfg.macro_cycle.start_year = 1992 + 2 * (seed as i32 % 6);
            cfg.property.player_initial = 5.0e6;
            let mut w = TowerWorld::new(cfg);
            w.run(900);
            w.letting_agent = true;
            let slots = [w.floors + 1, w.floors + 2, w.floors + 3];
            for s in slots {
                w.buy_floor(s).unwrap();
            }
            for day in 0..8 * 365 {
                if day % 30 == 0 && day < 6 * 365 {
                    for s in slots {
                        for v in s * w.suites_per_floor..(s + 1) * w.suites_per_floor {
                            match plan {
                                "rent -20%" => w.set_ask(v, 0.8).unwrap(),
                                "rent +25%" => w.set_ask(v, 1.25).unwrap(),
                                "elevator car" if day == 0 && v == s * w.suites_per_floor && s == slots[0] => {
                                    w.add_elevator_car(1).unwrap();
                                    works += 300_000.0;
                                }
                                _ => {}
                            }
                            if !w.lettable(v) {
                                continue;
                            }
                            let (size, fit) = match plan {
                                "plain pairs" => (2, None),
                                "tech fit-out" => (1, Some(Sector::TechStartup)),
                                "tech pairs" => (2, Some(Sector::TechStartup)),
                                "health pairs" => (2, Some(Sector::HealthClinic)),
                                "cafe kitchens" => (1, Some(Sector::AmenityCafe)),
                                _ => (1, None),
                            };
                            let mut cost = 0;
                            if plan == "renovate" && w.property.condition[v] < 0.7 {
                                cost += w.renovate(v).unwrap_or(0);
                            } else if w.bays_of(v) < size {
                                cost += w.combine(v).unwrap_or(0);
                            } else if let Some(s) = fit.filter(|&s| w.property.fit[v] != Fit::For(s)) {
                                cost += w.fit_out(v, Fit::For(s)).unwrap_or(0);
                            }
                            works += credits(cost);
                        }
                    }
                }
                w.step();
                rent += credits(w.stats.player_rent);
            }
            let p = w.portfolio();
            value += credits(p.value);
            let_share += p.let_suites as f64 / p.suites as f64;
        }
        let n = runs as f64;
        println!("{plan:<18} rent {:>8.0}  works {:>8.0}  end value {:>9.0}  let {:>3.0}%   total {:>9.0}", rent / n, works / n, value / n, 100.0 * let_share / n, (rent + value - works) / n);
    }
}
