//! Left-hand control panel: tools, view options, shocks and every tunable parameter.

use std::ops::RangeInclusive;

use bevy_egui::egui::{self, emath::Numeric};
use life_towers::evolve::{NUM_TRAITS, TRAIT_NAMES};
use life_towers::{CycleSource, NUM_SECTORS, Sector, SimConfig, credits};

use super::Game;
use super::art::Art;
use super::theme::{self, thousands};
use super::map::{Layer, Tool};

fn slider<N: Numeric>(ui: &mut egui::Ui, value: &mut N, range: RangeInclusive<N>, label: &str, tip: &str) {
    ui.add(egui::Slider::new(value, range).text(label)).on_hover_text(tip);
}

fn section(ui: &mut egui::Ui, title: &str, open: bool, add: impl FnOnce(&mut egui::Ui)) {
    egui::CollapsingHeader::new(egui::RichText::new(title).strong()).default_open(open).show(ui, add);
}

pub fn controls(ui: &mut egui::Ui, game: &mut Game) {
    ui.spacing_mut().slider_width = 110.0;

    if game.career.is_some() {
        section(ui, "Places", true, |ui| super::places::show(ui, game));
    }
    section(ui, "Property", true, |ui| super::office::show(ui, game));
    section(ui, "Letting", true, |ui| super::letting::inbox(ui, game));
    section(ui, "Bank", true, |ui| super::office::bank(ui, game));
    section(ui, "For sale", true, |ui| super::office::for_sale(ui, game));

    section(ui, "Build", false, |ui| {
        let mut tools = vec![
            (Tool::Inspect, "Select", "Click an office to see and change it."),
            (Tool::BuildFloor, "Build floor", "Click the first empty floor of a tower to build all of it. It will be yours."),
            (Tool::BuildSuite, "Build suite", "Click or drag to build one suite at a time."),
        ];
        if game.world.sandbox {
            tools.push((Tool::Seed, "Place tenant", "Hand-pick a business for a vacant office."));
        } else if game.view.tool == Tool::Seed {
            game.view.tool = Tool::Inspect;
        }
        for (tool, name, tip) in tools {
            ui.radio_value(&mut game.view.tool, tool, name).on_hover_text(tip);
        }
        if game.view.tool == Tool::Seed {
            egui::ComboBox::from_label("tenant trade").selected_text(game.view.seed_sector.name()).show_ui(ui, |ui| {
                for s in Sector::ALL {
                    ui.selectable_value(&mut game.view.seed_sector, s, s.name());
                }
            });
        }
        ui.checkbox(&mut game.world.sandbox, "Sandbox: everything is free").on_hover_text("Outside money pays for whatever you do, works finish at once, and you can place tenants.");
        ui.add_space(4.0);
        let cost = thousands(game.cfg.elevator.car_cost as f64);
        for t in 0..game.world.num_towers {
            ui.horizontal(|ui| {
                ui.label(format!("Tower {}: {} cars, {:.1} min wait", t + 1, game.world.tower_cars[t], game.world.elevators[t].wait));
                let tip = format!("Costs {cost}. Shorter waits for everyone upstairs. You need to own a floor in the tower.");
                if ui.small_button("Add car").on_hover_text(tip).clicked() {
                    let result = game.world.add_elevator_car(t).map(|()| format!("Added an elevator car to tower {}.", t + 1));
                    game.report(result);
                }
            });
        }
    });

    section(ui, "View", true, |ui| {
        egui::ComboBox::from_label("layer").selected_text(game.view.layer.name()).width(190.0).show_ui(ui, |ui| {
            for layer in Layer::ALL {
                ui.selectable_value(&mut game.view.layer, layer, layer.name());
            }
        });
        if game.view.layer.per_sector() {
            egui::ComboBox::from_label("trade").selected_text(Sector::from_idx(game.view.layer_sector).name()).show_ui(ui, |ui| {
                for s in Sector::ALL {
                    ui.selectable_value(&mut game.view.layer_sector, s.idx(), s.name());
                }
            });
        }
        if game.view.layer == Layer::Trait {
            egui::ComboBox::from_label("trait").selected_text(TRAIT_NAMES[game.view.layer_trait].0).show_ui(ui, |ui| {
                for k in 0..NUM_TRAITS {
                    ui.selectable_value(&mut game.view.layer_trait, k, TRAIT_NAMES[k].0);
                }
            });
        }
        let mut fit = game.view.zoom == 0.0;
        ui.horizontal(|ui| {
            if ui.checkbox(&mut fit, "Fit city to window").changed() {
                game.view.zoom = if fit { 0.0 } else { game.view.cell.max(32.0) };
            }
        });
        if !fit {
            slider(ui, &mut game.view.zoom, 3.0..=128.0, "zoom", "Size of one bay on screen, in points. Scroll or pinch over the city does the same.");
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut game.view.show_people, "People").on_hover_text("Shown when paused or when time runs at an hour a second or slower.");
            ui.checkbox(&mut game.view.use_sprites, "Pixel-art tiles");
            if ui.small_button("Reload").on_hover_text("Re-read the PNG files in the sprite folder.").clicked() {
                game.reload_art();
                game.status = format!("Loaded {} of {} sprite tiles.", game.art.loaded(), Art::total());
            }
        });
        ui.label(
            egui::RichText::new(format!(
                "{} of {} tiles found in {}",
                game.art.loaded(),
                Art::total(),
                game.art.dir.display()
            ))
            .color(theme::TEXT_SECONDARY)
            .small(),
        );
        for problem in &game.art.problems {
            ui.label(egui::RichText::new(problem).color(theme::WARNING).small());
        }
    });

    section(ui, "Market shocks", false, |ui| {
        ui.label(egui::RichText::new("Multiply the demand arriving from outside the city.").color(theme::TEXT_SECONDARY).small());
        for k in 0..NUM_SECTORS {
            slider(ui, &mut game.world.demand_shock[k], 0.0..=2.5, Sector::from_idx(k).name(), "1.0 is normal demand.");
        }
        ui.horizontal(|ui| {
            if ui.button("Recession").on_hover_text("Halve outside demand for every sector.").clicked() {
                game.world.demand_shock = [0.5; NUM_SECTORS];
            }
            if ui.button("Boom").clicked() {
                game.world.demand_shock = [1.5; NUM_SECTORS];
            }
            if ui.button("Normal").clicked() {
                game.world.demand_shock = [1.0; NUM_SECTORS];
            }
        });
    });

    ui.add_space(6.0);
    ui.label(egui::RichText::new("PARAMETERS").color(theme::TEXT_SECONDARY).small());
    parameters(ui, &mut game.cfg);

    section(ui, "Free play", false, |ui| {
        ui.label(egui::RichText::new("A city of your own design, outside the career.").color(theme::TEXT_SECONDARY).small());
        let w = &mut game.new_city;
        slider(ui, &mut w.towers, 1..=12, "towers", "");
        slider(ui, &mut w.floors, 4..=120, "floors", "");
        slider(ui, &mut w.suites_per_floor, 5..=24, "bays per floor", "");
        ui.horizontal(|ui| {
            ui.label("seed");
            ui.add(egui::DragValue::new(&mut w.seed)).on_hover_text("Decides who turns up, and the order and strength of booms and busts.");
        });
        slider(ui, &mut game.new_start, 1990..=2020, "first year", "");
        let mut pre = w.initial_built_floors.first().copied().unwrap_or(1);
        slider(ui, &mut pre, 1..=w.floors, "floors pre-built", "Applied to every tower. The default city staggers them instead.");
        if w.initial_built_floors.len() != 1 || w.initial_built_floors[0] != pre {
            if ui.ctx().input(|i| i.pointer.any_down()) || w.initial_built_floors.len() == 1 {
                w.initial_built_floors = vec![pre];
            }
        }
        if ui.button(if game.career.is_some() { "End career and build" } else { "Raze and rebuild" }).on_hover_text(if game.career.is_some() { "Ends the career, and starts a city with these dimensions." } else { "Start a fresh city with these dimensions and the current parameters." }).clicked() {
            game.reset_city();
        }
    });

    section(ui, "Config file", false, |ui| {
        ui.text_edit_singleline(&mut game.config_path);
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                game.status = match game.cfg.save(std::path::Path::new(&game.config_path)) {
                    Ok(()) => format!("Saved parameters to {}.", game.config_path),
                    Err(e) => format!("Could not save: {e}"),
                };
            }
            if ui.button("Load").clicked() {
                match SimConfig::load(std::path::Path::new(&game.config_path)) {
                    Ok(cfg) => {
                        game.new_city = cfg.world.clone();
                        game.cfg = cfg;
                        game.status = format!("Loaded parameters from {}. City dimensions apply on rebuild.", game.config_path);
                    }
                    Err(e) => game.status = format!("Could not load: {e}"),
                }
            }
            if ui.button("Defaults").clicked() {
                game.cfg = SimConfig::default();
                game.status = "Restored the built-in calibration.".to_owned();
            }
        });
    });

    ui.add_space(8.0);
    let l = &game.world.ledger;
    ui.label(
        egui::RichText::new(format!(
            "Money in the city {}\nEntered from outside {}\nLeft the city {}",
            thousands(credits(l.internal_total(game.world.firm_cash_total()))),
            thousands(credits(l.external_in)),
            thousands(credits(l.external_out))
        ))
        .color(theme::TEXT_SECONDARY)
        .small(),
    );
}

fn parameters(ui: &mut egui::Ui, cfg: &mut SimConfig) {
    section(ui, "Rent", false, |ui| {
        let r = &mut cfg.rent;
        slider(ui, &mut r.base, 0.0..=60.0, "base", "Rent per suite per day on an empty ground-level floor.");
        slider(ui, &mut r.lobby_premium, 0.0..=2.0, "lobby premium", "Extra rent for street frontage on floor 0.");
        slider(ui, &mut r.height_premium, 0.0..=0.1, "height premium", "Fractional premium per floor of height (beta).");
        slider(ui, &mut r.scarcity, 0.0..=6.0, "scarcity", "Premium when a floor is completely full (gamma). This drives the rent spiral.");
        slider(ui, &mut r.exponent, 0.5..=8.0, "exponent", "How late the scarcity premium kicks in as a floor fills (p).");
    });
    section(ui, "Travel time", false, |ui| {
        let t = &mut cfg.travel;
        ui.label(
            egui::RichText::new("In minutes. Between floors people take the quicker of the stairs or the elevator.")
                .color(theme::TEXT_SECONDARY)
                .small(),
        );
        slider(ui, &mut t.walk_minutes_per_suite, 0.0..=1.0, "walk past a suite", "");
        slider(ui, &mut t.stairs_minutes_per_floor, 0.05..=2.0, "stairs per floor", "");
        slider(ui, &mut t.ride_minutes_per_floor, 0.01..=0.6, "elevator per floor", "Elevator speed. Slower cars also come round less often, so waits grow too.");
        slider(ui, &mut t.stop_minutes, 0.0..=2.0, "doors and boarding", "");
        slider(ui, &mut t.staff_trips, 0.0..=12.0, "staff trips per day", "Each trip between street and desk comes out of the paid day.");
        slider(ui, &mut t.workday_minutes, 240.0..=900.0, "paid day", "");
    });
    section(ui, "Bills and savings", false, |ui| {
        let f = &mut cfg.firm;
        slider(ui, &mut f.rent_every, 1..=90, "days between rent bills", "Counted from the day each lease was signed.");
        slider(ui, &mut f.payday_every, 1..=60, "days between paydays", "");
        slider(ui, &mut f.reserve_days, 0.0..=365.0, "savings target (days)", "Owners build up this many days of fixed costs before paying investors.");
        slider(ui, &mut f.hire_reserve_days, 0.0..=180.0, "savings to hire (days)", "");
        slider(ui, &mut f.shock_chance, 0.0..=0.05, "surprise bill chance", "Per business per day.");
        slider(ui, &mut f.shock_days, 0.0..=60.0, "surprise bill size", "In days of fixed costs.");
    });
    section(ui, "Founding", false, |ui| {
        let b = &mut cfg.birth;
        slider(ui, &mut b.founding_rate, 0.0..=0.2, "founder arrival", "Chance per day that an eligible vacant suite gets a founder.");
        slider(ui, &mut b.min_margin, -20.0..=40.0, "minimum margin", "Projected profit per day a startup must clear.");
        slider(ui, &mut b.max_elevator_load, 0.2..=4.0, "elevator limit", "No founding on floors whose elevator load exceeds this.");
        slider(ui, &mut b.stigma_penalty, 0.0..=4.0, "stigma penalty", "How much a recent bankruptcy raises the bar for the next tenant.");
        slider(ui, &mut b.stigma_decay, 0.95..=0.999, "stigma memory", "Fraction of stigma that survives each day.");
        slider(ui, &mut b.mutation, 0.0..=0.3, "trait mutation", "How far a spin-off's traits drift from its parent's.");
    });
    section(ui, "Learning", false, |ui| {
        let e = &mut cfg.evolution;
        slider(ui, &mut e.learning, 0.0..=1.0, "learning", "How readily businesses change their ways. 0 leaves only inheritance.");
        slider(ui, &mut e.copy_share, 0.0..=1.0, "how much they copy", "How far they go towards their neighbour's way of doing things.");
        slider(ui, &mut e.copy_error, 0.0..=0.4, "copying errors", "Small mistakes are where new ideas come from.");
        slider(ui, &mut e.trial_days, 10..=365, "trial (days)", "After this long, a change that did not help is undone.");
        slider(ui, &mut e.curiosity, 0.0..=1.0, "curiosity", "How likely a healthy business is to try something. Trouble makes it likelier.");
        slider(ui, &mut e.cost_days, 0.0..=15.0, "cost of change", "In days of fixed costs.");
        slider(ui, &mut e.respect_for_savings, 0.0..=6.0, "respect for savings", "How much a neighbour's savings count as success, next to its profit.");
    });
    section(ui, "Leases", false, |ui| {
        let l = &mut cfg.lease;
        slider(ui, &mut l.applicant_rate, 0.0..=0.3, "applicants", "Chance per day that somebody looks at an empty office of yours.");
        slider(ui, &mut l.applicant_days, 5..=120, "days they wait", "");
        slider(ui, &mut l.deposit_days, 0..=180, "deposit (days)", "Days of rent held against a tenant going under.");
        slider(ui, &mut l.break_days, 0..=365, "break fee (days)", "Most days of rent a tenant owes for leaving early.");
        slider(ui, &mut l.yearly_rise, 0.0..=0.1, "yearly rise", "");
        slider(ui, &mut l.agent_fee_days, 0..=60, "agent's fee (days)", "");
    });
    section(ui, "Businesses", false, |ui| {
        let f = &mut cfg.firm;
        slider(ui, &mut f.suite_max_heads, 4..=60, "suite capacity", "Most employees one suite holds.");
        slider(ui, &mut f.hire_utilization, 0.5..=2.0, "hire above", "Hire when demand won exceeds this multiple of capacity.");
        slider(ui, &mut f.fire_utilization, 0.1..=1.0, "lay off below", "Lay off when demand won falls below this multiple of capacity.");
        slider(ui, &mut f.growth_step, 0.02..=0.5, "staffing step", "Share of headcount hired or laid off each payday.");
        slider(ui, &mut f.brand_initial, 0.1..=1.0, "newcomer capacity", "Effective capacity of a brand-new business.");
        slider(ui, &mut f.brand_days, 1..=720, "days to mature", "How long a business takes to become fully established.");
        ui.checkbox(&mut f.relocation, "Businesses relocate when priced out");
        slider(ui, &mut f.moving_cost, 0.0..=10_000.0, "moving cost", "");
    });
    section(ui, "Market", false, |ui| {
        let m = &mut cfg.market;
        slider(ui, &mut m.epsilon_unserved, 0.1..=200.0, "unserved residual", "Capacity within easy reach at which half of the customers still give up.");
        slider(ui, &mut m.input_dependency, 0.0..=0.9, "input dependency", "Capacity a business loses when its own suppliers are missing.");
        slider(ui, &mut m.noise, 0.0..=0.3, "capacity noise", "Random per-business, per-day jitter.");
    });
    section(ui, "Elevators", false, |ui| {
        let e = &mut cfg.elevator;
        slider(ui, &mut e.persons_per_car, 4.0..=40.0, "people per car", "");
        slider(ui, &mut e.rush_minutes, 10.0..=180.0, "rush length (min)", "Everyone tries to arrive within this window. Staggered hours make it longer.");
        slider(ui, &mut e.stops_per_trip, 1.0..=20.0, "stops per trip", "");
        slider(ui, &mut e.crowding, 0.0..=10.0, "crowding", "How sharply waits grow once cars fill up.");
        slider(ui, &mut e.visitor_rush_share, 0.0..=1.0, "customers in the rush", "Share of the day's customers who ride during the rush.");
        slider(ui, &mut e.car_cost, 0.0..=1_000_000.0, "car cost", "");
    });
    section(ui, "Business cycle", false, |ui| {
        let c = &mut cfg.macro_cycle;
        egui::ComboBox::from_label("source").selected_text(if c.source == CycleSource::History { "History" } else { "Simple wave" }).show_ui(ui, |ui| {
            ui.selectable_value(&mut c.source, CycleSource::History, "History");
            ui.selectable_value(&mut c.source, CycleSource::Wave, "Simple wave");
        });
        if c.source == CycleSource::History {
            slider(ui, &mut c.remix, 0.0..=1.0, "remix by seed", "0 replays US history exactly. 1 lets the city's seed reorder and reshape the real cycles.");
            slider(ui, &mut c.economy_sensitivity, 0.0..=15.0, "economy swing", "How hard property prices and the headline figure react.");
            slider(ui, &mut c.growth, 0.0..=1.5, "long-run growth", "Share of each industry's long-run growth or decline that reaches the city.");
            for k in 0..NUM_SECTORS {
                slider(ui, &mut c.sensitivity[k], 0.0..=15.0, Sector::from_idx(k).name(), "Demand swings this many times harder than employment did.");
            }
            return;
        }
        slider(ui, &mut c.amplitude, 0.0..=0.9, "amplitude", "Outside demand swings by this fraction each cycle.");
        slider(ui, &mut c.period, 60..=3600, "period (days)", "");
    });
    section(ui, "Property market", false, |ui| {
        let p = &mut cfg.property;
        slider(ui, &mut p.cap_rate, 0.03..=0.2, "yield buyers want", "Lower means dearer floors.");
        slider(ui, &mut p.price_sensitivity, 0.0..=20.0, "price swing", "How much prices move with the economy.");
        slider(ui, &mut p.loan_rate, 0.0..=0.15, "interest rate", "");
        slider(ui, &mut p.max_loan, 0.0..=0.9, "largest loan", "As a share of what your property is worth.");
        slider(ui, &mut p.fit_bonus, 0.0..=0.6, "right fit-out", "Extra output for a tenant in space fitted out for its trade.");
        slider(ui, &mut p.fit_penalty, 0.0..=0.6, "wrong fit-out", "");
        slider(ui, &mut p.wear_per_year, 0.0..=0.3, "wear per year", "");
    });
    section(ui, "Finance", false, |ui| {
        let f = &mut cfg.finance;
        slider(ui, &mut f.vc_inflow, 0.0..=2000.0, "venture inflow", "Outside money entering the venture pool each day.");
        slider(ui, &mut f.vc_cap, 0.0..=2_000_000.0, "venture cap", "Inflow stops above this.");
        slider(ui, &mut f.dividend_rate, 0.0..=0.5, "dividend rate", "Share of cash above the savings target paid to investors each day.");
        slider(ui, &mut f.landlord_vc_share, 0.0..=1.0, "rent re-invested", "Share of rent the landlord puts into the venture pool.");
        slider(ui, &mut f.household_leak, 0.0..=0.5, "wages leaving", "Share of unspent wages that leaves the city each day.");
        slider(ui, &mut f.maintenance_per_suite, 0.0..=20.0, "upkeep per suite", "Landlord's cost per built suite per day, let or vacant.");
        slider(ui, &mut f.build_cost_per_suite, 0.0..=300_000.0, "build cost", "");
    });
    section(ui, "Sector economics", false, |ui| {
        let s = &mut cfg.sectors;
        egui::Grid::new("sectors").striped(true).spacing([6.0, 3.0]).show(ui, |ui| {
            ui.label("");
            for k in 0..NUM_SECTORS {
                ui.label(egui::RichText::new(theme::SECTOR_GLYPHS[k]).strong()).on_hover_text(Sector::from_idx(k).name());
            }
            ui.end_row();
            let row = |ui: &mut egui::Ui, name: &str, tip: &str, values: &mut [f32; NUM_SECTORS], speed: f64| {
                ui.label(name).on_hover_text(tip);
                for v in values.iter_mut() {
                    ui.add(egui::DragValue::new(v).speed(speed).max_decimals(2));
                }
                ui.end_row();
            };
            row(ui, "wage", "Per employee per day, paid to households every payday.", &mut s.wage, 0.05);
            row(ui, "output", "Sales one employee can handle in a full working day.", &mut s.output_per_head, 0.05);
            row(ui, "opening", "Cost of opening the doors each day: utilities, cleaning, licences.", &mut s.overhead, 0.05);
            row(ui, "running", "Everything else per employee per day: software, vehicles, insurance, marketing.", &mut s.running_costs, 0.05);
            row(ui, "risk", "Size of surprise bills in this trade, next to the average.", &mut s.risk, 0.02);
            row(ui, "setup min", "Staff minutes lost each day to opening up and closing down.", &mut s.setup_minutes, 1.0);
            row(ui, "COGS", "Cost of goods sold, as a share of sales.", &mut s.cogs_share, 0.01);
            row(ui, "stock days", "Days of sales kept on the shelf.", &mut s.stock_days, 0.1);
            row(ui, "spoilage", "Share of stock lost each day.", &mut s.spoilage, 0.001);
            row(ui, "patience", "Minutes customers will travel: beyond this most give up.", &mut s.patience_minutes, 0.1);
            row(ui, "per visit", "Average sale per customer visit; sets how many people ride the elevator.", &mut s.spend_per_visit, 0.5);
            row(ui, "fit-out", "What the builders charge before opening.", &mut s.fitout_cost, 10.0);
            row(ui, "seed", "Venture capital a startup receives.", &mut s.seed_capital, 20.0);
            row(ui, "theta", "Unmet demand needed to found a business.", &mut s.birth_threshold, 0.02);
            row(ui, "outside", "Demand arriving from outside each tower per day.", &mut s.external_demand, 5.0);
            row(ui, "walk-in", "Share of outside demand that arrives through the lobby.", &mut s.external_lobby_share, 0.01);
            row(ui, "prestige", "Premium remote clients pay for height.", &mut s.height_prestige, 0.01);
            ui.label("staff").on_hover_text("Employees a startup begins with.");
            for v in s.startup_headcount.iter_mut() {
                ui.add(egui::DragValue::new(v).speed(0.1));
            }
            ui.end_row();
            ui.label("fit days").on_hover_text("Days between signing the lease and opening.");
            for v in s.fitout_days.iter_mut() {
                ui.add(egui::DragValue::new(v).speed(0.2));
            }
            ui.end_row();
            ui.label("wages pay").on_hover_text("Ticked: employees buy this with their wages. Unticked: the business pays (B2B).");
            for v in s.household_paid.iter_mut() {
                ui.checkbox(v, "");
            }
            ui.end_row();
        });
    });
    section(ui, "Need matrix", false, |ui| {
        ui.label(
            egui::RichText::new("Row: the business. Column: what each of its employees demands per day.")
                .color(theme::TEXT_SECONDARY)
                .small(),
        );
        egui::Grid::new("needs").striped(true).spacing([6.0, 3.0]).show(ui, |ui| {
            ui.label("");
            for k in 0..NUM_SECTORS {
                ui.label(egui::RichText::new(theme::SECTOR_GLYPHS[k]).strong()).on_hover_text(Sector::from_idx(k).name());
            }
            ui.end_row();
            for a in 0..NUM_SECTORS {
                ui.label(Sector::from_idx(a).name());
                for s in 0..NUM_SECTORS {
                    ui.add(egui::DragValue::new(&mut cfg.needs.matrix[a][s]).speed(0.01).max_decimals(2));
                }
                ui.end_row();
            }
        });
    });
}
