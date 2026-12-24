//! The career on screen: where the player is, the cities they already have, and the places
//! that have opened up to them.

use std::thread::JoinHandle;

use bevy_egui::egui;
use life_towers::career::{City, Place, kinds};
use life_towers::{Career, SimConfig, TowerWorld, credits};

use super::Game;
use super::office::note;
use super::theme::{self, compact};

/// A place being drawn up on another thread while the game waits.
pub struct Opening {
    place: Place,
    world: Option<JoinHandle<TowerWorld>>,
}

/// Something that cannot be undone, waiting for a second click.
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Sure {
    SellUp,
    StartOver,
    Leave,
}

enum Go {
    To(usize),
    Open(Place),
    SellUp,
    StartOver,
    Leave,
}

fn trades(p: &Place) -> String {
    format!("{} and {}", p.strong[0].name(), p.strong[1].name())
}

pub fn show(ui: &mut egui::Ui, game: &mut Game) {
    let Some(career) = &game.career else { return };
    let kind = career.here.kind();
    let mut go = None;

    ui.label(egui::RichText::new(&career.here.name).size(17.0).strong());
    note(ui, format!("{}. {}", kind.name, kind.about));
    note(ui, format!("Strong in {}. Nothing here may be taller than {} floors.", trades(&career.here), kind.floors));
    ui.add_space(4.0);

    let (worth, goal) = (career.worth(&game.world), career.goal());
    let share = (worth as f32 / goal as f32).clamp(0.0, 1.0);
    let what = match kinds().get(career.reached + 1) {
        Some(next) => format!("You are worth {} in all. At {}, {} open up to you.", compact(credits(worth)), compact(credits(goal)), next.many),
        None if career.finished(&game.world) => format!("You are worth {}. You have made it, and you can play on for as long as you like.", compact(credits(worth))),
        None => format!("You are worth {} in all. {} is the final goal.", compact(credits(worth)), compact(credits(goal))),
    };
    ui.label(what);
    ui.add(egui::ProgressBar::new(share).desired_height(8.0).fill(theme::SERIES_A));
    if worth <= 0 && game.world.ledger.player <= 0 {
        ui.label(egui::RichText::new("You have nothing left to build on. Start a new career below.").color(theme::WARNING));
    }

    let busy = game.opening.is_some();
    if !career.away.is_empty() {
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Your other cities").strong());
        for (k, City { place, world, .. }) in career.away.iter().enumerate() {
            let p = world.portfolio();
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy, egui::Button::new(format!("Go to {}", place.name))).on_hover_text("Your bank account goes with you. A letting agent looks after the city you leave.").clicked() {
                    go = Some(Go::To(k));
                }
                note(ui, if p.floors == 0 { "nothing owned".to_owned() } else { format!("{} floor{}, {:+.0} a day", p.floors, if p.floors == 1 { "" } else { "s" }, p.rent_per_day + p.desks_per_day - p.costs_per_day) });
            });
        }
    }

    let openings = career.openings();
    if !openings.is_empty() {
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Places to open in").strong());
        for place in openings {
            let k = place.kind();
            ui.horizontal(|ui| {
                let tip = format!("{}\n{} building{} with {} bays a floor, up to {} floors.\nYou keep everything you own elsewhere.", k.about, k.towers, if k.towers == 1 { "" } else { "s" }, k.bays, k.floors);
                if ui.add_enabled(!busy, egui::Button::new(format!("Open in {}", place.name))).on_hover_text(tip).clicked() {
                    go = Some(Go::Open(place.clone()));
                }
                note(ui, k.name.to_lowercase());
            });
            note(ui, format!("Strong in {}", trades(&place)));
        }
    }
    if let Some(o) = &game.opening {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format!("Travelling to {} ...", o.place.name));
        });
    }

    ui.add_space(6.0);
    let owned = game.world.portfolio();
    if owned.floors > 0 || owned.rented_offices > 0 {
        let cash = compact(credits(game.world.worth_if_sold()));
        if sure(ui, &mut game.sure, Sure::SellUp, "Sell everything here", &format!("Sell it all, and have {cash} in cash")) {
            go = Some(Go::SellUp);
        }
    }
    egui::CollapsingHeader::new("New career").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("seed");
            ui.add(egui::DragValue::new(&mut game.new_seed).range(0..=0x7fff_ffffu64)).on_hover_text("Decides the economy and which places there are.");
        });
        if sure(ui, &mut game.sure, Sure::StartOver, "Start again in a small town", "Give up this career and start again") {
            go = Some(Go::StartOver);
        }
    });

    if sure(ui, &mut game.sure, Sure::Leave, "Back to the menu", "Leave this career. It is not saved") {
        go = Some(Go::Leave);
    }

    match go {
        Some(Go::To(k)) => game.travel(k),
        Some(Go::Open(place)) => game.open_in(place),
        Some(Go::SellUp) => {
            let cash = game.world.sell_up();
            game.report(Ok(format!("Sold everything here. You have {}.", compact(credits(cash)))));
        }
        Some(Go::Leave) => game.leaving = true,
        Some(Go::StartOver) => game.start_career(SimConfig::default(), game.new_seed, 0),
        None => {}
    }
}

/// A button that asks once more. True on the second click.
fn sure(ui: &mut egui::Ui, asked: &mut Option<Sure>, what: Sure, first: &str, then: &str) -> bool {
    if *asked != Some(what) {
        if ui.button(first).clicked() {
            *asked = Some(what);
        }
        return false;
    }
    let mut yes = false;
    ui.horizontal_wrapped(|ui| {
        yes = ui.button(egui::RichText::new(then).color(theme::WARNING)).clicked();
        if yes || ui.button("No").clicked() {
            *asked = None;
        }
    });
    yes
}

impl Game {
    pub(super) fn start_career(&mut self, base: SimConfig, seed: u64, rung: usize) {
        let (career, world) = Career::begin(&base, seed, rung);
        (self.world, self.career, self.opening) = (world, Some(career), None);
        // The next one should be another country, unless the player picks its seed.
        self.new_seed = seed.wrapping_add(1) & 0x7fff_ffff;
        self.histories.clear();
        self.history.clear();
        self.arrived("Click an office to see its floor, then buy it. People will apply for its empty offices, and you choose.".to_owned());
    }

    /// Everything on screen that belonged to another city.
    pub(super) fn arrived(&mut self, status: String) {
        self.cfg = self.world.cfg.clone();
        self.new_start = self.cfg.macro_cycle.start_year;
        self.perf_mark = (self.world.phase_nanos.iter().sum(), self.world.tick);
        self.applicants_seen = self.world.applicants.len();
        self.last_phase = self.world.cycle.phase;
        self.view.start_over();
        (self.sure, self.status) = (None, status);
        self.push_history();
        self.verify();
    }

    fn travel(&mut self, to: usize) {
        let Some(career) = &mut self.career else { return };
        let from = career.here.seed;
        career.travel(&mut self.world, to);
        let (seed, name) = (career.here.seed, career.here.name.clone());
        self.swap_history(from, seed);
        self.arrived(format!("Back in {name}."));
    }

    fn open_in(&mut self, place: Place) {
        let Some(career) = &self.career else { return };
        let (p, cfg, seed, day) = (place.clone(), self.world.cfg.clone(), career.seed, self.world.tick);
        // Giving a big city its past takes a second or two: too long to hold up the window.
        self.opening = Some(Opening { place, world: Some(std::thread::spawn(move || p.arrive(&cfg, seed, day, 0))) });
    }

    /// Move in once the new place is ready. Time stands still until then.
    pub(super) fn finish_opening(&mut self) {
        if !self.opening.as_ref().is_some_and(|o| o.world.as_ref().is_some_and(|w| w.is_finished())) {
            return;
        }
        let Some(Opening { place, world: Some(thread) }) = self.opening.take() else { return };
        let (Ok(new), Some(career)) = (thread.join(), &mut self.career) else {
            self.status = format!("Could not open in {}.", place.name);
            return;
        };
        let (from, seed, name) = (career.here.seed, place.seed, place.name.clone());
        career.open(&mut self.world, place, new);
        self.swap_history(from, seed);
        self.arrived(format!("Welcome to {name}. A letting agent looks after what you own elsewhere."));
    }

    fn swap_history(&mut self, from: u64, to: u64) {
        let next = self.histories.remove(&to).unwrap_or_default();
        self.histories.insert(from, std::mem::replace(&mut self.history, next));
    }

    /// Note the day in the charts of every city.
    pub(super) fn push_history(&mut self) {
        let money = self.money();
        self.history.push(&self.world, money);
        for c in self.career.iter().flat_map(|c| &c.away) {
            self.histories.entry(c.place.seed).or_default().push(&c.world, money);
        }
    }

    /// Net worth, property and loans in every city together. Worked out from the books as they
    /// are now: a city's daily figures were drawn up while the account was in its hands.
    pub(super) fn money(&self) -> [f64; 3] {
        let away = self.career.iter().flat_map(|c| &c.away).map(|c| &c.world);
        let (mut value, mut loan) = (0, 0);
        for w in std::iter::once(&self.world).chain(away) {
            value += w.portfolio().value;
            loan += w.ledger.loan;
        }
        [self.world.ledger.player + value - loan, value, loan].map(credits)
    }

    /// The other cities' day, and whether something bigger has opened up.
    pub(super) fn career_day(&mut self) {
        let Some(career) = &mut self.career else { return };
        let lost = career.step_away(&mut self.world);
        if !lost.is_empty() {
            self.status = format!("{}: you ran out of cash, and the bank sold floors of yours in {}.", self.world.date(), lost.join(" and "));
        }
        if self.world.tick % 25 == 0 {
            if let Some((name, v)) = career.away.iter().find_map(|c| c.world.check_invariants().err().map(|v| (c.place.name.clone(), v))) {
                self.invariants = Err(format!("{name}: {:?}", v[0]));
            }
        }
        if career.climb(&self.world) {
            self.running = false;
            self.status = format!("{}: {} have opened up to you. See Places, on the left.", self.world.date(), kinds()[career.reached].many);
        } else if !self.finished && career.finished(&self.world) {
            (self.finished, self.running) = (true, false);
            self.status = format!("{}: you are worth {}. You have made it!", self.world.date(), compact(credits(career.goal())));
        }
    }
}
