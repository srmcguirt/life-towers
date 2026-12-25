//! The game window. Bevy draws the city ([`city`]); egui lays the panels, words and signs
//! over it ([`map`], [`office`], [`letting`], [`panels`], [`charts`]).

mod art;
mod charts;
mod city;
mod letting;
mod map;
mod office;
mod panels;
mod places;
pub mod real;
mod theme;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::{
    App, AppExit, Assets, Handle, Image, Camera2d, ClearColor, Commands, DefaultPlugins, ImagePlugin, IntoScheduleConfigs, MessageWriter, Msaa, On, PluginGroup, PostUpdate, ResMut, Resource, Startup, TransformSystems, Update,
    Window, WindowPlugin,
};
use bevy::render::gpu_readback::{Readback, ReadbackComplete};
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::window::WindowResizeConstraints;
use bevy::winit::{UpdateMode, WinitSettings};
use bevy_egui::{EguiContexts, EguiPlugin, EguiPostUpdateSet, EguiPrimaryContextPass, egui};
use life_towers::career::SETTLE;
use life_towers::config::WorldCfg;
use life_towers::people::{DAY_END, DAY_START};
use life_towers::{ActionError, Career, Phase, SimConfig, TickStats, TowerWorld, credits};

use art::Art;
use charts::History;
use map::View;
use theme::{compact, thousands};
pub use map::Layer;

/// Minutes of each day that are played out; the empty night is skipped.
const DAY: f32 = DAY_END - DAY_START;
/// Name and speed in minutes per second.
const SPEEDS: [(&str, f32); 7] = [
    ("10 min", 10.0),
    ("1 hour", 60.0),
    ("1 day", DAY),
    ("1 week", 7.0 * DAY),
    ("1 month", 30.0 * DAY),
    ("1 year", 365.0 * DAY),
    ("3 years", 1095.0 * DAY),
];


/// Start-up options from the command line.
#[derive(Default)]
pub struct Options {
    pub config: Option<PathBuf>,
    pub sprite_dir: Option<PathBuf>,
    /// One city on its own, without the career. Always so with a settings file.
    pub free: bool,
    /// Which kind of place the career starts in, counted from 0.
    pub rung: usize,
    /// Seed of the career; by default a different one every time.
    pub seed: Option<u64>,
    /// Days to simulate before the first frame, after buying.
    pub warmup: u64,
    pub layer: Option<Layer>,
    /// Suite size in points; unset fits the city to the window.
    pub zoom: Option<f32>,
    pub paused: bool,
    /// Time of day to start at, in minutes.
    pub minute: Option<f32>,
    /// Speed in minutes per second.
    pub speed: Option<f32>,
    /// Towers and floors to buy at the start, counted from 0.
    pub buy: Vec<(usize, usize)>,
    /// Tower, floor and suite to select, counted from 0.
    pub select: Option<(usize, usize, usize)>,
    /// Render one frame to this PNG and exit.
    pub screenshot: Option<PathBuf>,
}

#[derive(Resource)]
pub struct Game {
    world: TowerWorld,
    /// The parameters being edited; pushed into the world whenever they change.
    cfg: SimConfig,
    new_city: WorldCfg,
    view: View,
    history: History,
    career: Option<Career>,
    /// Charts of the cities the player is not in, by the place's seed.
    histories: HashMap<u64, History>,
    opening: Option<places::Opening>,
    sure: Option<places::Sure>,
    /// Go back to the title screen.
    leaving: bool,
    new_seed: u64,
    /// The last goal has been reached and celebrated.
    finished: bool,
    art: Art,
    /// Goes up whenever the pictures are read again.
    art_edition: u32,
    pub(crate) pause_for_applicants: bool,
    applicants_seen: usize,
    running: bool,
    /// Minutes per second.
    speed: f32,
    /// Time of day, in minutes past midnight.
    minute: f32,
    pub(crate) loan_step: f64,
    pub(crate) new_start: i32,
    last_phase: Phase,
    status: String,
    invariants: Result<(), String>,
    config_path: String,
    perf_mark: (u64, u64),
    micros_per_tick: f32,
    /// Save a picture here once this many frames have been drawn, then quit.
    shot: Option<(PathBuf, u32)>,
    /// Size of the whole window, in points.
    screen: egui::Vec2,
}

impl Game {
    pub fn new(options: Options) -> Self {
        let (cfg, mut status) = match &options.config {
            Some(path) => match SimConfig::load(path) {
                Ok(cfg) => (cfg, format!("Loaded {}.", path.display())),
                Err(e) => (SimConfig::default(), format!("Could not load config ({e}); using the defaults.")),
            },
            None => (SimConfig::default(), String::new()),
        };
        let sprite_dir = options.sprite_dir.clone().unwrap_or_else(|| PathBuf::from("assets/sprites"));
        if status.is_empty() {
            status = "Click an office to see its floor, then buy it. People will apply for its empty offices, and you choose.".to_owned();
        }
        let (career, world) = if options.free || options.config.is_some() {
            (None, TowerWorld::settled(cfg, SETTLE))
        } else {
            let clock = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.as_millis() as u64);
            let (career, world) = Career::begin(&cfg, options.seed.unwrap_or_else(clock), options.rung);
            (Some(career), world)
        };
        let mut game = Game {
            cfg: world.cfg.clone(),
            new_city: world.cfg.world.clone(),
            view: View::default(),
            history: History::default(),
            histories: HashMap::new(),
            opening: None,
            sure: None,
            leaving: false,
            new_seed: career.as_ref().map_or(1, |c| (c.seed + 1) & 0x7fff_ffff),
            finished: false,
            career,
            art: Art::load(&sprite_dir),
            art_edition: 0,
            pause_for_applicants: false,
            applicants_seen: 0,
            running: !options.paused,
            speed: options.speed.unwrap_or(SPEEDS[0].1),
            minute: options.minute.unwrap_or(8.0 * 60.0),
            loan_step: 100_000.0,
            new_start: world.cfg.macro_cycle.start_year,
            last_phase: world.cycle.phase,
            status,
            invariants: Ok(()),
            config_path: "config/user.toml".to_owned(),
            perf_mark: (0, 0),
            micros_per_tick: 0.0,
            shot: options.screenshot.map(|path| (path, 60)),
            screen: egui::vec2(1560.0, 960.0),
            world,
        };
        if let Some(layer) = options.layer {
            game.view.layer = layer;
        }
        if let Some(zoom) = options.zoom {
            game.view.zoom = zoom.clamp(3.0, 128.0);
        }
        game.push_history();
        for (t, f) in options.buy {
            let slot = t * game.world.floors + f;
            let result = game.world.buy_floor(slot).map(|_| format!("Bought {} of tower {}.", office::floor_name(f), t + 1));
            game.report(result);
        }
        for _ in 0..options.warmup {
            game.step_once();
        }
        if let Some((t, f, x)) = options.select.filter(|&(t, f, x)| t < game.world.num_towers && f < game.world.floors && x < game.world.suites_per_floor) {
            game.view.selected = Some(game.world.idx(t, f, x));
        }
        game
    }

    fn step_once(&mut self) {
        self.world.step();
        if self.world.tick % 25 == 0 {
            self.verify();
        }
        let before = std::mem::take(&mut self.status);
        self.career_day();
        let news = !self.status.is_empty();
        if !news {
            self.status = before;
        }
        self.push_history();
        let waiting = self.world.applicants.len();
        if waiting > self.applicants_seen && self.pause_for_applicants && !self.world.letting_agent {
            self.running = false;
        }
        self.applicants_seen = waiting;
        let lost = self.world.stats.floors_foreclosed;
        if lost > 0 {
            self.status = format!("{}: you ran out of cash, and the bank sold {lost} of your floors.", self.world.date());
        }
        let phase = self.world.cycle.phase;
        if phase != self.last_phase {
            self.last_phase = phase;
            if lost == 0 && !news {
                self.status = match phase {
                    Phase::Recession => format!("{}: a recession has begun. Floors get cheaper and tenants weaker.", self.world.date()),
                    Phase::Recovery => format!("{}: the economy is recovering.", self.world.date()),
                    Phase::Boom => format!("{}: the economy is booming.", self.world.date()),
                    Phase::Normal => format!("{}: the economy is back to normal.", self.world.date()),
                };
            }
        }
    }

    /// Show the outcome of something the player did.
    pub(crate) fn report(&mut self, result: Result<String, ActionError>) {
        self.status = result.unwrap_or_else(|e| format!("Not done: {e}."));
        let mut stats = std::mem::take(&mut self.world.stats);
        stats.fill_from(&self.world);
        self.world.stats = stats;
        self.verify();
    }

    fn verify(&mut self) {
        self.invariants = self.world.check_invariants().map_err(|v| format!("{:?}", v[0]));
    }

    pub(crate) fn reset_city(&mut self) {
        // A place's rents and custom belong to the career, not to a city of one's own.
        let mut cfg = if self.career.take().is_some() { SimConfig::default() } else { self.cfg.clone() };
        (self.opening, self.sure) = (None, None);
        self.histories.clear();
        cfg.world = self.new_city.clone();
        cfg.macro_cycle.start_year = self.new_start;
        let sandbox = self.world.sandbox;
        self.world = TowerWorld::settled(cfg, SETTLE);
        self.world.sandbox = sandbox;
        self.cfg = self.world.cfg.clone();
        self.new_city = self.cfg.world.clone();
        self.history.clear();
        self.push_history();
        self.perf_mark = (0, 0);
        self.view.start_over();
        self.minute = 8.0 * 60.0;
        self.last_phase = self.world.cycle.phase;
        self.invariants = Ok(());
        self.status = "A fresh city.".to_owned();
    }

    fn advance(&mut self, ctx: &egui::Context) {
        self.finish_opening();
        if self.opening.is_some() {
            // Keep looking: nothing else would wake a paused window up.
            ctx.request_repaint();
            return;
        }
        if !self.running {
            return;
        }
        // Real time, so that a fast screen does not make the days shorter.
        self.minute += ctx.input(|i| i.unstable_dt).min(0.1) * self.speed;
        let started = Instant::now();
        while self.minute >= DAY_END {
            self.step_once();
            self.minute -= DAY;
            if !self.running {
                break;
            }
            if started.elapsed() > Duration::from_millis(12) {
                // Cannot keep up at this speed: drop the backlog rather than freeze the UI.
                self.minute = self.minute.min(DAY_END);
                break;
            }
        }
        let total: u64 = self.world.phase_nanos.iter().sum();
        let ticks = self.world.tick - self.perf_mark.1;
        if ticks >= 20 {
            self.micros_per_tick = (total - self.perf_mark.0) as f32 / ticks as f32 / 1000.0;
            self.perf_mark = (total, self.world.tick);
        }
    }

    /// Is time slow enough to watch people move?
    fn lively(&self) -> bool {
        !self.running || self.speed <= 60.0
    }

    pub(crate) fn reload_art(&mut self) {
        self.art = Art::load(&self.art.dir.clone());
        self.art_edition += 1;
    }

    /// The drawing list for this frame.
    fn paint(&mut self) -> Vec<city::Quad> {
        let lively = self.lively();
        city::paint(&self.world, &mut self.view, &self.art, self.minute, lively)
    }

    /// Select the next office that needs an answer.
    fn next_letter(&mut self) {
        let mut offices: Vec<usize> = self.world.applicants.iter().map(|a| a.office as usize).collect();
        offices.extend(self.world.renewals.iter().filter(|r| r.answer == life_towers::Answer::Pending).map(|r| r.office as usize));
        offices.sort_unstable();
        offices.dedup();
        let here = self.view.selected.map_or(0, |v| self.world.anchor_of(v) + 1);
        if let Some(&next) = offices.iter().find(|&&o| o >= here).or(offices.first()) {
            self.view.go_to(&self.world, next);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(self.career.as_ref().map_or("Life Towers", |c| &c.here.name));
            ui.separator();
            if ui.button(if self.running { "Pause" } else { "Run" }).clicked() {
                self.running = !self.running;
            }
            if ui.add_enabled(!self.running && self.opening.is_none(), egui::Button::new("Next day")).clicked() {
                self.step_once();
            }
            ui.separator();
            ui.label("Each second:");
            for (name, speed) in SPEEDS {
                ui.selectable_value(&mut self.speed, speed, name);
            }
            let letters = self.world.applicants.len() + self.world.renewals.iter().filter(|r| r.answer == life_towers::Answer::Pending).count();
            if letters > 0 && !self.world.letting_agent {
                ui.separator();
                let text = egui::RichText::new(format!("{letters} waiting for an answer")).color(theme::GLYPH_INK);
                if ui.add(egui::Button::new(text).fill(theme::MINE)).on_hover_text("Go to the next applicant or renewal.").clicked() {
                    self.next_letter();
                }
            }
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let s: &TickStats = &self.world.stats;
            let tile = |ui: &mut egui::Ui, label: &str, value: String, tip: &str| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(egui::RichText::new(label).small().color(theme::TEXT_SECONDARY));
                    ui.label(egui::RichText::new(value).size(17.0).strong());
                })
                .response
                .on_hover_text(tip);
                ui.add_space(10.0);
            };
            let clock = if self.lively() { format!("{}, {:02}:{:02}", self.world.date(), self.minute as u32 / 60, self.minute as u32 % 60) } else { self.world.date().to_string() };
            tile(ui, "Date", clock, "The books close once a day. In between, you can watch the day go by.");
            tile(
                ui,
                "Economy",
                format!("{}, {:.0}%", self.world.cycle.phase.name(), 100.0 * self.world.cycle.economy),
                "100% is normal. It moves the demand from outside the city and the price of floors.",
            );
            tile(ui, "Your cash", compact(credits(self.world.ledger.player)), "Rent comes in; upkeep, interest and building work go out.");
            let day = s.portfolio.rent_per_day - s.portfolio.costs_per_day;
            tile(ui, "A day", format!("{day:+.0}"), "Your tenants' rent, less upkeep and interest.");
            tile(ui, "Property", compact(credits(s.portfolio.value)), "What your floors here would fetch today, before fees.");
            tile(ui, "Loan", compact(credits(self.world.ledger.loan)), "Raised on your property here.");
            tile(ui, "Net worth", compact(self.money()[0]), "Cash and property less loans, in all your cities.");
            ui.separator();
            tile(ui, "Businesses", thousands(s.total_firms() as f64), "In the whole city.");
            tile(ui, "Employees", thousands(s.total_heads() as f64), "");
            tile(ui, "Let", format!("{:.0}%", 100.0 * s.occupancy()), "Share of all built suites that are let.");
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.status);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.micros_per_tick > 0.0 {
                    ui.label(egui::RichText::new(format!("{:.0} us per day", self.micros_per_tick)).color(theme::TEXT_SECONDARY));
                    ui.separator();
                }
                match &self.invariants {
                    Ok(()) => {
                        ui.label("Invariants hold");
                        let (r, painter) = ui.allocate_painter(egui::Vec2::splat(10.0), egui::Sense::hover());
                        painter.circle_filled(r.rect.center(), 4.0, theme::GOOD);
                    }
                    Err(v) => {
                        ui.label(format!("Invariant violated: {v}"));
                        let (r, painter) = ui.allocate_painter(egui::Vec2::splat(12.0), egui::Sense::hover());
                        let b = r.rect;
                        painter.add(egui::Shape::convex_polygon(vec![b.center_top(), b.right_bottom(), b.left_bottom()], theme::CRITICAL, egui::Stroke::NONE));
                    }
                }
                let imbalance = self.world.ledger.imbalance(self.world.firm_cash_total());
                ui.separator();
                ui.label(egui::RichText::new(format!("money imbalance {imbalance}")).color(theme::TEXT_SECONDARY))
                    .on_hover_text("Cash in every account, minus the starting total, minus net inflow from outside. Must be exactly zero.");
            });
        });
    }

    /// The whole window, apart from the picture of the city.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.advance(&ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) && ctx.memory(|m| m.focused().is_none()) {
            self.running = !self.running;
        }

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("controls").default_size(330.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| panels::controls(ui, self));
        });
        egui::Panel::right("charts").default_size(380.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.history.show(ui));
        });
        // No background here: this is where the city shows through.
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let pictures = self.art.loaded() > 0;
            if let Some(result) = map::show(ui, &mut self.world, &mut self.view, pictures) {
                self.report(result);
            }
        });

        // Push edited parameters into the simulation; read back what sanitising made of them.
        if self.cfg != self.world.cfg {
            self.world.set_config(self.cfg.clone());
            self.cfg = self.world.cfg.clone();
        }
    }
}

// ---- Bevy --------------------------------------------------------------------

/// Open the window and play.
pub fn run(options: Options) {
    let window = Window {
        title: "Life Towers".to_owned(),
        resolution: (1560, 960).into(),
        resize_constraints: WindowResizeConstraints { min_width: 1100.0, min_height: 640.0, ..Default::default() },
        visible: options.screenshot.is_none(),
        ..Default::default()
    };
    App::new()
        .add_plugins(DefaultPlugins.set(ImagePlugin::default_nearest()).set(WindowPlugin { primary_window: Some(window), ..Default::default() }))
        .add_plugins(EguiPlugin::default())
        .insert_resource(ClearColor(city::color(theme::SURFACE)))
        .insert_resource(Game::new(options))
        .init_resource::<city::Stage>()
        .add_systems(Startup, set_up)
        .add_systems(Update, (pace, take_picture, leave))
        .add_systems(EguiPrimaryContextPass, windows)
        // The panels decide where the city shows, so the picture follows them, in the same frame.
        .add_systems(PostUpdate, (city::show, city::aim).chain().after(EguiPostUpdateSet::EndPass).before(TransformSystems::Propagate))
        .run();
}

/// Where a picture for `--screenshot` is drawn. macOS does not draw windows that are hidden
/// behind others, so pictures never go through the window.
#[derive(Resource)]
struct Canvas(Handle<Image>);

fn set_up(mut commands: Commands, game: bevy::prelude::Res<Game>, mut images: ResMut<Assets<Image>>) {
    let mut camera = commands.spawn((Camera2d, Msaa::Off));
    if game.shot.is_some() {
        let size = 2.0 * game.screen;
        let mut canvas = Image::new_target_texture(size.x as u32, size.y as u32, TextureFormat::Rgba8UnormSrgb, None);
        canvas.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let canvas = images.add(canvas);
        camera.insert(RenderTarget::Image(ImageRenderTarget { handle: canvas.clone(), scale_factor: 2.0 }));
        commands.insert_resource(Canvas(canvas));
    }
}

fn windows(mut contexts: EguiContexts, mut game: ResMut<Game>, mut dressed: bevy::prelude::Local<bool>) -> bevy::prelude::Result {
    let ctx = contexts.ctx_mut()?;
    if !*dressed {
        ctx.set_theme(egui::Theme::Dark);
        *dressed = true;
    }
    game.screen = ctx.viewport_rect().size();
    let mut ui = egui::Ui::new(ctx.clone(), "window".into(), egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.viewport_rect()));
    game.draw(&mut ui);
    Ok(())
}

/// Draw as fast as the screen allows while time runs, and only when needed while it does not.
/// The two halves of the game are separate programs in one file, so going to the other starts it
/// afresh with these arguments.
fn start_again(args: &[String]) -> std::io::Result<()> {
    std::process::Command::new(std::env::current_exe()?).args(args).spawn().map(drop)
}

fn leave(mut game: ResMut<Game>, mut exit: MessageWriter<AppExit>) {
    if std::mem::take(&mut game.leaving) {
        match start_again(&[]) {
            Ok(()) => drop(exit.write(AppExit::Success)),
            Err(e) => eprintln!("Could not go back to the menu: {e}"),
        }
    }
}

fn pace(game: bevy::prelude::Res<Game>, mut settings: ResMut<WinitSettings>) {
    let idle = !game.running && game.shot.is_none();
    settings.focused_mode = if idle { UpdateMode::reactive(Duration::from_millis(200)) } else { UpdateMode::Continuous };
    settings.unfocused_mode = if idle { UpdateMode::reactive_low_power(Duration::from_secs(1)) } else { UpdateMode::Continuous };
}

fn take_picture(mut commands: Commands, mut game: ResMut<Game>, canvas: Option<bevy::prelude::Res<Canvas>>) {
    let (Some((_, frames)), Some(canvas)) = (&mut game.shot, canvas) else { return };
    if *frames > 0 {
        *frames -= 1;
        if *frames == 0 {
            commands.spawn(Readback::texture(canvas.0.clone())).observe(save_picture);
        }
    }
}

fn save_picture(picture: On<ReadbackComplete>, mut game: ResMut<Game>, mut exit: MessageWriter<AppExit>) {
    let Some((path, _)) = game.shot.take() else { return };
    save_png(&path, &picture.data, game.screen);
    exit.write(AppExit::Success);
}

/// Save what the graphics card drew for a window of this size, in points.
fn save_png(path: &std::path::Path, data: &[u8], screen: egui::Vec2) {
    let (w, h) = ((2.0 * screen.x) as u32, (2.0 * screen.y) as u32);
    // Rows may be padded to suit the graphics card.
    let stride = data.len() / h as usize;
    let rgb = image::RgbImage::from_fn(w, h, |x, y| {
        let at = y as usize * stride + 4 * x as usize;
        image::Rgb([data[at], data[at + 1], data[at + 2]])
    });
    if let Err(e) = rgb.save(path) {
        eprintln!("screenshot failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use life_towers::Fit;

    fn game(select: (usize, usize, usize)) -> Harness<'static, Game> {
        let options = Options { paused: true, select: Some(select), sprite_dir: Some("no-such-folder".into()), free: true, ..Default::default() };
        let game = Game::new(options);
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, game: &mut Game| game.draw(ui), game);
        h.run_steps(3);
        h
    }

    fn press(h: &mut Harness<'static, Game>, label: &str) {
        h.get_by_label_contains(label).click();
        h.run_steps(3);
    }

    /// Buy a floor, improve a vacant office on it and borrow, using only the buttons.
    #[test]
    fn a_player_can_buy_and_improve_a_floor_from_the_panel() {
        // Find a floor that is affordable and has an empty office.
        let probe = game((0, 0, 0));
        let w = &probe.state().world;
        let v = (0..w.total_suites()).find(|&v| w.lettable(v) && w.can_combine(v) == Err(ActionError::NotYours) && w.buy_price(w.floor_slot(v)) < w.ledger.player / 2);
        let v = v.expect("an affordable floor with a vacant office");
        let at = w.coords(v);
        drop(probe);

        let mut h = game(at);
        press(&mut h, "Buy floor:");
        assert!(h.state().world.is_mine(v), "{}", h.state().status);
        assert!(h.state().world.stats.portfolio.floors == 1, "the tiles update at once");
        press(&mut h, "Tech: ");
        assert_eq!(h.state().world.property.fit[v], Fit::For(life_towers::Sector::TechStartup), "{}", h.state().status);
        assert!(h.state().world.property.works[v] > 0);
        press(&mut h, "Borrow");
        assert!(h.state().world.ledger.loan > 0, "{}", h.state().status);
        press(&mut h, "Repay");
        assert_eq!(h.state().world.ledger.loan, 0);
        press(&mut h, "Sell floor for");
        assert!(!h.state().world.is_mine(v));
        assert!(h.state().invariants.is_ok());
    }

    #[test]
    fn clicking_the_city_selects_an_office_and_time_runs_at_every_speed() {
        let mut h = game((0, 0, 0));
        h.state_mut().view.selected = None;
        h.run_steps(1);
        // Somewhere in the middle of the ground floors there is a suite.
        for x in [420.0, 520.0, 620.0, 720.0] {
            let pos = egui::pos2(x, 890.0);
            h.hover_at(pos);
            h.run_steps(1);
            h.drag_at(pos);
            h.run_steps(1);
            h.drop_at(pos);
            h.run_steps(2);
        }
        assert!(h.state().view.selected.is_some());

        press(&mut h, "Next day");
        assert_eq!(h.state().world.tick, 1);
        press(&mut h, "Run");
        for (name, speed) in SPEEDS {
            h.state_mut().speed = speed;
            let (day, minute) = (h.state().world.tick, h.state().minute);
            h.run_steps(5);
            assert!((h.state().world.tick, h.state().minute) > (day, minute), "time stands still at {name}");
        }
        assert!(h.state().invariants.is_ok());
    }

    /// Every map layer draws, whatever is going on in the city.
    #[test]
    fn every_layer_draws() {
        let mut h = game((0, 0, 0));
        for layer in Layer::ALL {
            h.state_mut().view.layer = layer;
            h.run_steps(1);
        }
    }
    /// Choose a tenant for an empty office, run a workspace, and rent somebody else's office.
    #[test]
    fn a_player_can_choose_tenants_and_run_a_workspace() {
        let mut h = game((0, 0, 0));
        let w = &mut h.state_mut().world;
        w.ledger.player += 5_000_000_00;
        w.ledger.external_in += 5_000_000_00;
        let slot = (0..w.floor_built.len()).filter(|&s| w.floor_built[s] > w.floor_occupied[s] + 2).max_by_key(|&s| w.floor_built[s] - w.floor_occupied[s]).expect("a floor with room");
        w.buy_floor(slot).unwrap();
        // Wait for a choice of tenants.
        let office = (0..400)
            .find_map(|_| {
                h.state_mut().step_once();
                let w = &h.state().world;
                w.applicants.iter().map(|a| a.office as usize).find(|&o| w.applicants.iter().filter(|a| a.office as usize == o).count() > 1)
            })
            .expect("two applicants for one office");
        h.run_steps(2);
        press(&mut h, "waiting for an answer");
        assert!(h.state().view.selected.is_some());
        h.state_mut().view.selected = Some(office);
        h.run_steps(2);
        let waiting = h.state().world.applicants.iter().filter(|a| a.office as usize == office).count();
        h.get_all_by_label("Decline").last().unwrap().click();
        h.run_steps(3);
        assert_eq!(h.state().world.applicants.iter().filter(|a| a.office as usize == office).count(), waiting - 1, "{}", h.state().status);
        h.get_all_by_label("Accept").next().unwrap().click();
        h.run_steps(3);
        let w = &h.state().world;
        let i = w.business_at(office).unwrap_or_else(|| panic!("nobody moved in: {}", h.state().status));
        assert!(w.pop.lease[i].deposit > 0 && w.lease_left(i) >= 365);

        // Desks by the day.
        let w = &h.state().world;
        let empty = (slot * w.suites_per_floor..(slot + 1) * w.suites_per_floor).find(|&v| w.lettable(v)).expect("another empty office");
        h.state_mut().view.selected = Some(empty);
        h.run_steps(2);
        press(&mut h, "Shared workspace: ");
        for _ in 0..90 {
            h.state_mut().step_once();
        }
        h.run_steps(2);
        assert!(h.state().world.workspace_at(empty).is_some(), "{}", h.state().status);
        assert!(h.get_all_by_label_contains("a desk for the day").next().is_some());

        // Somebody else's office, on a head lease.
        let w = &h.state().world;
        let other = (0..w.total_suites()).find(|&v| w.head_rent(v).is_ok()).expect("an office to rent");
        h.state_mut().view.selected = Some(other);
        h.run_steps(2);
        press(&mut h, "Rent this office: ");
        assert!(h.state().world.head_lease(other).is_some(), "{}", h.state().status);
        press(&mut h, "Hand it back: ");
        assert!(h.state().world.head_lease(other).is_none(), "{}", h.state().status);
        assert!(h.state().invariants.is_ok());
    }

    /// The promise of the wide pictures: an office is one picture, however wide it is.
    #[test]
    fn a_wide_office_is_drawn_as_one_picture() {
        let options = Options { paused: true, zoom: Some(32.0), minute: Some(600.0), sprite_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sprites").into()), free: true, ..Default::default() };
        let mut game = Game::new(options);
        game.view.cell = 32.0;
        let quads = game.paint();
        let w = &game.world;
        let mut widths = [0; art::WIDEST + 1];
        for v in (0..w.total_suites()).filter(|&v| w.suite_built[v] && w.anchor_of(v) == v) {
            let (t, f, x) = w.coords(v);
            let left = (t as f32 * (w.suites_per_floor as f32 + map::GAP) + x as f32) * art::BAY;
            let (bottom, width) = (f as f32 * art::BAY, w.bays_of(v) as f32 * art::BAY);
            let rooms: Vec<_> = quads.iter().filter(|q| q.tile > art::PEOPLE && q.y == bottom && q.h == art::BAY && q.z < 2.0 && q.x >= left && q.x < left + width).collect();
            let boarded = w.business_at(v).is_none() && w.stigma[v] > 0.3;
            assert!(rooms.len() == 1 || boarded, "{} bays at {v} took {} pictures", w.bays_of(v), rooms.len());
            assert_eq!(rooms.iter().map(|q| q.w).sum::<f32>(), width);
            widths[w.bays_of(v)] += 1;
        }
        assert!(widths[2] > 0, "the city has offices of more than one bay: {widths:?}");
        assert!(quads.iter().any(|q| q.tile == art::PEOPLE), "people are about at ten in the morning");
        game.minute = 4.0 * 60.0;
        assert!(!game.paint().iter().any(|q| q.tile == art::PEOPLE), "and nobody is at four");
    }

    /// Bevy ends up showing exactly what the drawing list says, also when it shrinks.
    #[test]
    fn sprites_follow_the_drawing_list() {
        use bevy::prelude::{AssetApp, AssetPlugin, MinimalPlugins, Sprite, Visibility};
        let options = Options { paused: true, minute: Some(600.0), sprite_dir: Some("no-such-folder".into()), free: true, ..Default::default() };
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .insert_resource(ClearColor::default())
            .insert_resource(Game::new(options))
            .init_resource::<city::Stage>()
            .add_systems(PostUpdate, city::show);
        let shown = |app: &mut App, minute: f32| {
            app.world_mut().resource_mut::<Game>().minute = minute;
            app.update();
            app.update();
            let wanted = app.world_mut().resource_mut::<Game>().paint().len();
            let mut sprites = app.world_mut().query::<(&Sprite, &Visibility)>();
            (sprites.iter(app.world()).filter(|s| *s.1 != Visibility::Hidden).count(), wanted)
        };
        let busy = shown(&mut app, 600.0);
        assert_eq!(busy.0, busy.1);
        let night = shown(&mut app, 240.0);
        assert_eq!(night.0, night.1);
        assert!(night.0 < busy.0);
        let again = shown(&mut app, 600.0);
        assert_eq!(again, busy);
    }

    /// From a small town to a county seat and back, with the buttons.
    #[test]
    fn a_career_leads_to_other_cities_and_back() {
        let options = Options { paused: true, sprite_dir: Some("no-such-folder".into()), seed: Some(5), ..Default::default() };
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, game: &mut Game| game.draw(ui), Game::new(options));
        h.run_steps(3);
        let home = h.state().career.as_ref().unwrap().here.clone();
        assert_eq!((home.rung, h.state().world.num_towers), (0, 1));
        let w = &mut h.state_mut().world;
        let slot = (0..w.floor_built.len()).filter(|&s| w.floor_built[s] > 0).min_by_key(|&s| w.buy_price(s)).unwrap();
        w.buy_floor(slot).expect("the stake buys a floor");
        // A windfall opens the next kind of place, and stops the clock to say so.
        w.wire(1_000_000_00);
        h.state_mut().running = true;
        h.state_mut().step_once();
        assert!(!h.state().running && h.state().status.contains("county seats"), "{}", h.state().status);
        h.run_steps(3);

        let place = h.state().career.as_ref().unwrap().openings()[0].clone();
        press(&mut h, &format!("Open in {}", place.name));
        for _ in 0..600 {
            if h.state().opening.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
            h.run_steps(1);
        }
        let g = h.state();
        assert_eq!((g.career.as_ref().unwrap().here.clone(), g.world.num_towers), (place.clone(), 2));
        assert!(g.world.ledger.player > 900_000_00, "the money came along");
        let before = g.money()[0];
        for _ in 0..40 {
            h.state_mut().step_once();
        }
        h.run_steps(2);
        assert!((h.state().money()[0] / before - 1.0).abs() < 0.2);

        press(&mut h, &format!("Go to {}", home.name));
        let g = h.state();
        assert_eq!(g.career.as_ref().unwrap().here, home);
        assert!(g.world.is_mine(slot * g.world.suites_per_floor) && g.world.tick == 41);
        press(&mut h, "Sell everything here");
        assert!(h.state().world.portfolio().floors > 0, "it asks first");
        press(&mut h, "Sell it all");
        assert_eq!(h.state().world.portfolio().floors, 0, "{}", h.state().status);
        assert!(h.state().invariants.is_ok(), "{:?}", h.state().invariants);
    }
}
