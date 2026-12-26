//! Real places in three dimensions: the Deep Creek school site and what the player makes of it.
//! Bevy draws the neighborhood ([`scene`]); egui lays the panels over it ([`screens`]).

mod dock;
mod find;
mod kit;
mod managers;
mod menus;
mod partners;
mod projects;
mod saves;
mod scene;
mod screens;
mod settings;
mod surroundings;
mod town;
mod work;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::anti_alias::smaa::Smaa;
use bevy::app::OnAppExitSystems;
use bevy::asset::embedded_asset;
use bevy::camera::{CameraOutputMode, Hdr, ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::fullscreen_material::FullscreenMaterialPlugin;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster, ShadowFilteringMethod};
use bevy::prelude::*;
use bevy::render::gpu_readback::{Readback, ReadbackComplete};
use bevy::render::render_resource::{BlendState, TextureFormat, TextureUsages};
use bevy::window::{PrimaryWindow, WindowMode, WindowResizeConstraints};
use bevy::winit::{UpdateMode, WinitSettings};
use bevy_egui::{EguiContexts, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext, egui};
use life_towers::city::CityData;
use life_towers::live;
use life_towers::site::layout;
use life_towers::site::map::{Lot, SiteMap};
use life_towers::site::venture::MONTH;
use life_towers::site::{Deal, Holding, Outlook, SlumpOdds, Plan, Site, Stage, Village};
use life_towers::{Sector, business_name};

use super::theme;
pub use dock::{Layer, Tab};
pub use menus::Page;
use kit::{Ink, Kit, Lines, Tint};
use scene::{Land, Look, Phase};

/// How much of the sunset the map gets. The key art has all of it, and the map stays clear to play on.
const DRAMA: f32 = 0.35;
const FIRST: &str = "deep-creek";
const FOV: f32 = 0.72;

#[derive(Default)]
pub struct Options {
    /// A folder in assets/sites to look around in, instead of playing Deep Creek.
    pub map: Option<String>,
    pub seed: Option<u64>,
    /// Days to play before the first frame, answering every question the obvious way.
    pub warmup: u32,
    /// Play until this stage instead: "building" or "open".
    pub until: Option<String>,
    /// Begin with the empty lot next to the school and less money.
    pub small: bool,
    /// Buy the next place too, once building has begun.
    pub second: bool,
    pub plan: Option<Plan>,
    pub preview: bool,
    /// Where to look from: east, north, turn and tilt in degrees, distance in metres.
    pub look: Option<[f32; 5]>,
    pub screenshot: Option<PathBuf>,
    /// Open this on the dock, color the map, or choose a spot for a third building.
    pub tab: Option<Tab>,
    pub layer: Option<Layer>,
    pub place: bool,
    /// Begin with the city map open.
    pub city: bool,
    /// The city to do that in, by the name of its file, if it is not the first one.
    pub town: Option<String>,
    /// Look for another city by this name.
    pub find: Option<String>,
    /// Begin with the page about work for other companies open.
    pub work: bool,
    /// Buy this empty lot on the first day and look at it.
    pub lot: Option<String>,
    /// A picture for menus: no panels, and the light at full strength.
    pub art: bool,
    /// Begin on this screen instead of in the game.
    pub page: Option<Page>,
}

/// The camera, circling a point on the ground.
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub focus: Vec3,
    /// Direction it looks in, in degrees clockwise from north, and how far down.
    pub turn: f32,
    pub tilt: f32,
    pub far: f32,
}

impl Eye {
    const SITE: Eye = Eye { focus: Vec3::new(0.0, 2.0, 10.0), turn: -28.0, tilt: 33.0, far: 400.0 };
    const PLAZA: Eye = Eye { focus: Vec3::new(15.0, 2.0, 75.0), turn: 75.0, tilt: 17.0, far: 98.0 };
    const AREA: Eye = Eye { focus: Vec3::new(0.0, 0.0, 0.0), turn: -20.0, tilt: 38.0, far: 1500.0 };

    const CORNER: Eye = Eye { focus: Vec3::new(33.0, 2.0, 133.0), turn: -48.0, tilt: 27.0, far: 125.0 };

    /// Where to see a whole plot from.
    fn over(site: &Site) -> Eye {
        if let Some(lot) = &site.lot {
            let (at, size) = lot.middle();
            return Eye { focus: kit::at(at, 2.0), turn: lot.facing() - 28.0, tilt: 34.0, far: 45.0 + 1.7 * size };
        }
        if site.id == "corner-lot" { Eye::CORNER } else { Eye::SITE }
    }

    fn new(l: [f32; 5]) -> Eye {
        Eye { focus: Vec3::new(l[0], 2.0, -l[1]), turn: l[2], tilt: l[3], far: l[4] }
    }

    fn transform(&self) -> Transform {
        let (t, p) = (self.turn.to_radians(), self.tilt.to_radians());
        let ahead = Vec3::new(t.sin() * p.cos(), -p.sin(), -t.cos() * p.cos());
        Transform::from_translation(self.focus - ahead * self.far).looking_to(ahead, Vec3::Y)
    }

    /// Where a place is on the screen, and how far away.
    fn project(&self, p: Vec3, screen: egui::Vec2) -> Option<(egui::Pos2, f32)> {
        let q = self.transform().to_matrix().inverse().transform_point3(p);
        let k = 0.5 * screen.y / (FOV / 2.0).tan();
        (q.z < -1.0).then(|| (egui::pos2(0.5 * screen.x - q.x / q.z * k, 0.5 * screen.y + q.y / q.z * k), -q.z))
    }

    fn drag(&mut self, by: egui::Vec2, orbit: bool, height: f32) {
        if orbit {
            self.turn += 0.25 * by.x;
            self.tilt = (self.tilt + 0.2 * by.y).clamp(4.0, 88.0);
        } else {
            let k = 2.0 * self.far * (FOV / 2.0).tan() / height;
            let t = self.turn.to_radians();
            let (right, ahead) = (Vec3::new(t.cos(), 0.0, t.sin()), Vec3::new(t.sin(), 0.0, -t.cos()));
            self.focus += (-right * by.x + ahead * by.y / self.tilt.to_radians().sin().max(0.35)) * k;
            self.focus = self.focus.clamp(Vec3::new(-1300.0, 0.0, -1300.0), Vec3::new(1300.0, 200.0, 1300.0));
        }
    }

    fn zoom(&mut self, by: f32) {
        self.far = (self.far * (-0.0022 * by).exp()).clamp(18.0, 2400.0);
    }
}

#[derive(Resource)]
pub struct Real {
    site: &'static Site,
    /// The project on screen, and the company that owns it and the others.
    village: Village,
    holding: Holding,
    /// The plan being drawn up, and what it would lead to.
    plan: Plan,
    outlook: Outlook,
    /// How the same plan does in a hundred slumps.
    slump: SlumpOdds,
    /// What those two were worked out for: plan, month, and loan, reserve and the player's part in percent.
    planned: (Plan, u32, [u32; 3]),
    /// What investors last asked the player to bring to a new project in this city.
    asked: f64,
    /// Plots for sale that the player has already heard they could start on.
    known: BTreeSet<String>,
    running: bool,
    /// Days per second.
    speed: f32,
    passed: f32,
    /// Show the finished village instead of today.
    preview: bool,
    eye: Eye,
    goal: Eye,
    settings: settings::Settings,
    menus: menus::Menus,
    saves: saves::Saves,
    art: bool,
    sure: bool,
    status: String,
    seed: u64,
    screen: egui::Vec2,
    shot: Option<(PathBuf, u32)>,
    /// Real places around, by name.
    places: Vec<(String, life_towers::site::map::Point)>,
    /// Heights of the ground on screen, to draw over the scene in the right place, and of the map
    /// around the first site.
    land: Option<Arc<Land>>,
    home: Option<Arc<Land>>,
    /// What is open on the dock, how the map is colored, and what is about to be built.
    tab: Option<Tab>,
    layer: Option<Layer>,
    placing: Option<Plan>,
    /// The empty shop being improved, by its first unit.
    shop: Option<usize>,
    /// The deal to offer a new owner, and whether the community lender lends to them.
    deal: Deal,
    lend: bool,
    /// What was last said on screen, and until when it stays.
    said: (String, f64),
    /// Whether the list of projects is open.
    listing: bool,
    dressed: bool,
    /// Start the program again with these arguments.
    leave: Option<Vec<String>>,
    town: town::Town,
    /// Buildings for other companies.
    work: work::Work,
    /// The land around the lots, and what is still being downloaded.
    maps: surroundings::Maps,
    /// Only looking around, in a place that has no project yet.
    tour: Option<Tour>,
}

struct Tour {
    name: String,
    /// Size of the plot in square metres.
    plot: f32,
    /// Height of the ground in the middle of it.
    ground: f32,
}

/// The most the player will borrow and what they put aside, in percent of the cost, and their part of
/// what the owners bring.
fn percents(village: &Village) -> [u32; 3] {
    [village.venture.borrow_share, village.venture.reserve_share, village.venture.share()].map(|s| (100.0 * s).round() as u32)
}

impl Real {
    pub fn new(o: Options) -> Self {
        let site = if o.small { Site::corner_lot() } else { Site::deep_creek() };
        let clock = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.as_millis() as u64);
        let seed = o.seed.unwrap_or_else(clock) & 0x7fff_ffff;
        let (mut holding, mut village) = Holding::begin(site, seed);
        holding.list_lots(&village, town::list(&site.city));
        // Cities that were found before. A saved game brings those of its own.
        if !cfg!(test) {
            live::look_in(Path::new(live::HOME));
        }
        let visit = o.town.as_deref().and_then(town::by_slug);
        let slug = visit.unwrap_or(&site.city);
        holding.open(&village, slug, || town::list(slug));
        let plan = o.plan.unwrap_or_default().sensible(site);
        village.venture.revise(plan).expect("a new project can have any plan");
        // The project to look at, which is the first unless a lot was asked for.
        let mut main = 0;
        if let Some(id) = o.lot.as_ref().filter(|_| !o.city) {
            let found = holding.city_named(slug).and_then(|c| c.lots.iter().find(|l| l.id == *id)).map(|l| holding.on_lot_in(slug, &village, l).map_err(|no| no.to_string()));
            match found.unwrap_or(Err("There is no such lot.".into())) {
                Ok(lot) => match holding.start(&mut village, lot) {
                    Ok(()) => {
                        village.venture.revise(Plan::first(village.venture.site)).expect("a new project can have any plan");
                        main = 1;
                    }
                    Err(e) => eprintln!("{id}: {e}"),
                },
                Err(e) => eprintln!("{id}: {e}"),
            }
        }
        let mut town = town::Town::new(o.city, visit);
        if let Some(id) = o.lot.as_ref().filter(|_| o.city) {
            town.point_at(slug, holding.city_named(slug).expect("it is open"), id);
        }
        if let Some(words) = &o.find {
            town.look_for(words, o.screenshot.is_some());
        }
        let site = village.venture.site;
        let plan = village.venture.plan;
        let mut days = o.warmup;
        for _ in 0..40 * 365 {
            let stage = village.venture.stage;
            let there = match o.until.as_deref() {
                Some("building") => stage == Stage::Building && village.venture.progress() > 0.45,
                Some("loan") => stage == Stage::Ready,
                Some("trouble") => village.venture.trouble.is_some(),
                Some("open") => village.venture.opened.is_some_and(|d| village.venture.day > d + 420),
                Some("settled") => village.venture.can_add(village.venture.plan.with_building(false)).is_ok(),
                _ => days == 0,
            };
            if there || stage >= Stage::Sold {
                break;
            }
            let count = holding.projects(&village).len() as u32;
            for number in 0..count {
                holding.go(&mut village, number);
                obvious(&mut village);
            }
            holding.go(&mut village, main);
            if o.second && count == 1 && stage >= Stage::Building {
                let lot = holding.offers(&village).remove(0);
                if holding.start(&mut village, lot).is_ok() {
                    holding.go(&mut village, main);
                }
            }
            holding.step(&mut village);
            days = days.saturating_sub(1);
        }
        let (stage, plan_now) = (village.venture.stage, village.venture.plan);
        let tab = o.tab.or((stage <= Stage::Ready).then_some(Tab::Shops)).filter(|_| !o.place);
        let placing = o.place.then(|| plan_now.with_building(false)).filter(|p| p.sensible(site) == *p);
        let eye = o.look.map_or(Eye::over(site), Eye::new);
        let mut maps = surroundings::Maps::default();
        // A picture is taken once, so it waits for the download.
        let land = site.lot.as_ref().map(|l| maps.land(&site.city, l, o.screenshot.is_some()));
        let (outlook, slump) = (village.venture.outlook(plan), village.venture.slump_odds(plan));
        let status = village.venture.news.last().map_or_else(|| projects::today(site), |n| n.1.clone());
        let mut real = Real {
            site,
            asked: holding.asks(&village, site),
            known: projects::within_reach(&holding, &village),
            planned: (plan, village.venture.day / 30, percents(&village)),
            outlook,
            slump,
            plan,
            village,
            holding,
            running: false,
            speed: 30.0,
            passed: 0.0,
            preview: o.preview,
            eye,
            goal: eye,
            settings: Default::default(),
            menus: menus::Menus::at(o.page),
            saves: Default::default(),
            art: o.art,
            sure: false,
            status,
            seed,
            screen: egui::vec2(1560.0, 960.0),
            shot: o.screenshot.map(|p| (p, 150)),
            places: Vec::new(),
            land,
            home: None,
            tab,
            layer: o.layer.or(match tab { Some(Tab::Tenants) => Some(Layer::Rent), _ => None }),
            placing,
            shop: None,
            deal: Deal::Usual,
            lend: false,
            said: Default::default(),
            listing: false,
            dressed: false,
            town,
            work: work::Work::at(o.work),
            maps,
            leave: None,
            tour: None,
        };
        if o.work {
            real.look_for_work();
            real.work.pick = real.work.offers.first().map(|o| work::Pick::Offer(o.city.clone(), o.month));
        }
        real
    }

    /// Is what is on screen south of the equator? `home` is the land around the first site.
    fn southern(&self, home: &Land) -> bool {
        if self.site.lot.is_some() { CityData::named(&self.site.city).is_some_and(CityData::southern) } else { home.map.southern() }
    }

    fn step_once(&mut self) {
        let waiting = self.village.waiting();
        let (was, told, fine) = (self.village.venture.stage, self.village.venture.news.len(), self.village.venture.trouble.is_none());
        let words = self.holding.step(&mut self.village);
        let v = &self.village.venture;
        if v.news.len() > told
            && let Some((_, text)) = v.news.last()
        {
            self.status = text.clone();
        }
        let asks = matches!(v.stage, Stage::Planning | Stage::Refused | Stage::Ready | Stage::Open | Stage::Lost);
        if v.stage != was && asks || fine && v.trouble.is_some() || self.village.waiting() > waiting {
            self.running = false;
        }
        if self.settings.all_news && self.village.venture.news.len() > told {
            self.running = false;
        }
        // Time also stops when another project needs the player.
        if let Some(word) = words.last() {
            self.status = word.text.clone();
            self.running = false;
        }
        // Better terms open bigger places, so the player should hear of them.
        let mut notes = Vec::new();
        let asked = self.holding.asks(&self.village, self.site);
        if asked != self.asked {
            let more = if asked < self.asked { "Investors trust you more" } else { "Investors trust you less" };
            notes.push(format!("{more}: in your next project you pay {:.0}% of what the bank does not lend, not {:.0}%.", 100.0 * asked, 100.0 * self.asked));
            self.asked = asked;
        }
        for place in projects::within_reach(&self.holding, &self.village) {
            if self.known.insert(place.clone()) {
                notes.push(format!("You have your part for {place} now. Start on it from the list of your projects."));
            }
        }
        // There are always more offers, so nothing waits for the player to hear of them.
        if self.village.world.tick % MONTH as u64 == 0
            && let Some(text) = self.new_work()
            && notes.is_empty() && words.is_empty() && self.village.venture.news.len() == told
        {
            self.status = text;
        }
        if !notes.is_empty() {
            // It goes after the rest of today's news.
            if self.village.venture.news.len() > told || !words.is_empty() {
                notes.insert(0, std::mem::take(&mut self.status));
            }
            self.status = notes.join(" ");
            self.running = false;
        }
    }

    fn advance(&mut self, ctx: &egui::Context) {
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        // The camera glides to where it was sent, or is there at once.
        let k = if self.settings.jump { 1.0 } else { 1.0 - (-9.0 * dt).exp() };
        let e = &mut self.eye;
        // Turn the short way round.
        e.turn = self.goal.turn - (self.goal.turn - e.turn + 180.0).rem_euclid(360.0) + 180.0;
        e.focus = e.focus.lerp(self.goal.focus, k);
        e.turn += (self.goal.turn - e.turn) * k;
        e.tilt += (self.goal.tilt - e.tilt) * k;
        e.far += (self.goal.far - e.far) * k;
        let away = e.focus.distance(self.goal.focus) + (e.turn - self.goal.turn).abs() + (e.tilt - self.goal.tilt).abs() + (e.far - self.goal.far).abs();
        if away > 0.02 {
            ctx.request_repaint();
        }
        if self.running {
            // The time between two frames as it was. The other measure takes a frame for a sixtieth of a
            // second unless somebody asked for it, so that days flew by on a fast screen.
            self.passed += ctx.input(|i| i.unstable_dt).min(0.1) * self.speed;
            let started = Instant::now();
            while self.passed >= 1.0 && self.running {
                self.step_once();
                self.passed -= 1.0;
                if started.elapsed() > Duration::from_millis(10) {
                    self.passed = 0.0;
                }
            }
        }
        self.look_around(ctx);
        let v = &self.village.venture;
        let now = (self.plan, v.day / 30, percents(&self.village));
        if self.planned != now {
            self.planned = now;
            if v.stage < Stage::Sold {
                self.outlook = v.outlook(self.plan);
                self.slump = v.slump_odds(self.plan);
            }
        }
    }

    /// Sector and name of the business in every shop, in the order the scene wants them.
    fn tenants(village: &Village) -> Vec<Option<(Sector, String)>> {
        let w = &village.world;
        let plan = village.venture.plan;
        let mut out = Vec::new();
        for b in 0..plan.buildings as usize {
            for f in 0..plan.letting_floors(b as u32) as usize {
                for x in 0..life_towers::site::village::BAYS {
                    let i = w.business_at(w.anchor_of(w.idx(b, f, x)));
                    out.push(i.map(|i| (w.pop.sector[i], business_name(w.pop.uid[i], w.pop.sector[i]))));
                }
            }
        }
        out
    }

    /// How every plot on the map around the first site looks, whoever owns it.
    fn looks(&self) -> [Look; 2] {
        Site::all().map(|site| {
            let mine = self.holding.projects(&self.village).into_iter().find(|v| v.venture.site.id == site.id);
            mine.map_or(Look { plan: Plan::default().sensible(site), phase: Phase::Before, shops: Vec::new(), sold: 0, plaza: false, more: None }, |v| self.look(v))
        })
    }

    fn look(&self, village: &Village) -> Look {
        let v = &village.venture;
        let full = |plan: Plan| {
            let n = 8 * (0..plan.buildings).map(|b| plan.letting_floors(b)).sum::<u32>() as usize;
            (0..n).map(|k| Some(tint(theme::SECTOR_COLORS[[0, 3, 5, 3, 7, 0, 2, 6][k % 8]]))).collect()
        };
        let more = v.addition.map(|a| (a.plan, (20.0 * a.progress()) as u32));
        let show = |plan, phase, shops, sold| Look { plan, phase, shops, sold, plaza: v.early_plaza, more };
        if self.preview && village.number == self.village.number && v.stage < Stage::Open {
            return show(self.plan, Phase::Done, full(self.plan), self.plan.townhomes);
        }
        match v.stage {
            Stage::Building => show(v.plan, Phase::Building((20.0 * v.progress()) as u32), Vec::new(), 0),
            s if v.opened.is_some() || s > Stage::Building => {
                let shops = Real::tenants(village).into_iter().map(|t| t.map(|(s, _)| tint(theme::SECTOR_COLORS[s.idx()]))).collect();
                show(v.plan, Phase::Done, shops, v.homes_sold as u32)
            }
            _ => show(v.plan, Phase::Planned, Vec::new(), 0),
        }
    }
}

/// Do what most players would, for warming up.
fn obvious(village: &mut Village) {
    let v = &mut village.venture;
    match v.stage {
        Stage::Planning | Stage::Refused => drop(v.submit()),
        Stage::Ready => drop(v.close_loan()),
        Stage::Open => drop(v.refinance()),
        _ => {}
    }
    if v.trouble.is_some() && v.ask_for_time().is_err() {
        let _ = v.rescue();
    }
}

fn tint(c: egui::Color32) -> Tint {
    [c.r(), c.g(), c.b()].map(|v| v as f32 / 255.0)
}

// ---- Bevy --------------------------------------------------------------------

#[derive(Resource)]
struct Ground(Arc<Land>);
/// What everything is drawn with.
#[derive(Resource)]
struct Paper(Handle<Ink>);
#[derive(Resource)]
struct Canvas(Handle<Image>);
/// Everything around the first site, which is hidden while a lot elsewhere is on screen.
#[derive(Component, Clone)]
struct Home;
/// Everything around a lot elsewhere, for as long as that lot is on screen.
#[derive(Component, Clone)]
struct Away;
/// Part of the plot, drawn again when the project moves on.
#[derive(Component, Clone)]
struct Project;
#[derive(Component)]
struct Car {
    land: Arc<Land>,
    road: usize,
    along: f32,
    speed: f32,
    back: bool,
}
#[derive(Component)]
struct Walker {
    from: Vec2,
    to: Vec2,
    at: f32,
    speed: f32,
}

pub fn run(options: Options) {
    let folder = PathBuf::from("assets/sites").join(options.map.as_deref().unwrap_or(FIRST));
    let map = match SiteMap::load(&folder) {
        Ok(map) => map,
        Err(e) if options.map.is_some() => {
            eprintln!("There is no map of that place ({e}).\nThe places are the folders in assets/sites.");
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("The map of Deep Creek is missing ({e}).\nRun this from the project folder, or build the map again with: uv run tools/make_site.py");
            std::process::exit(1);
        }
    };
    let window = Window {
        title: format!("Life Towers: {}", if map.name.is_empty() { "Deep Creek" } else { &map.name }),
        resolution: (1560, 960).into(),
        resize_constraints: WindowResizeConstraints { min_width: 1100.0, min_height: 640.0, ..default() },
        visible: options.screenshot.is_none(),
        ..default()
    };
    let tour = options.map.as_deref().is_some_and(|p| p != FIRST);
    let picture = options.screenshot.is_some();
    let listed = options.page == Some(Page::Saved);
    let mut real = Real::new(options);
    if !picture || listed {
        real.saves.home = Some(saves::HOME.into());
    }
    // A picture always looks the same, whatever the player likes.
    if !picture {
        real.settings = settings::Settings::load("config/settings.toml".into());
        if !tour && real.menus.page.is_none() {
            real.settings.last_seed = Some(real.seed);
            real.settings.save();
        }
    }
    real.places = map.places.iter().map(|p| (p.name.clone(), p.at)).collect();
    let land = Arc::new(Land::new(map));
    real.home = Some(land.clone());
    real.land.get_or_insert(land.clone());
    if tour {
        // The ground here can be far above the sea.
        for eye in [&mut real.eye, &mut real.goal] {
            eye.focus.y += land.surface([eye.focus.x, -eye.focus.z]);
        }
        real.tour = Some(Tour { name: land.map.name.clone(), plot: life_towers::site::map::area(&land.map.plot), ground: real.goal.focus.y });
    }
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin { primary_window: Some(window), ..default() }));
    embedded_asset!(app, "ink.wesl");
    embedded_asset!(app, "lines.wesl");
    app.add_plugins((EguiPlugin::default(), MaterialPlugin::<Ink>::default(), FullscreenMaterialPlugin::<Lines>::default()))
        .insert_resource(ClearColor(Color::srgba(0.45, 0.35, 0.60, 7.9)))
        .insert_resource(DirectionalLightShadowMap { size: 4096 })
        .insert_resource(Ground(land))
        .insert_resource(real)
        .add_systems(PreStartup, |mut s: ResMut<EguiGlobalSettings>| s.auto_create_primary_context = false)
        .add_systems(Startup, set_up)
        .add_systems(Update, (build, drive, walk, aim, sun, pace, take_picture, frame, leave))
        .add_systems(EguiPrimaryContextPass, windows);
    save_at_the_end(&mut app);
    app.run();
}

#[allow(clippy::too_many_arguments)]
fn set_up(
    mut commands: Commands,
    real: Res<Real>,
    land: Res<Ground>,
    mut images: ResMut<Assets<Image>>,
    mut inks: ResMut<Assets<Ink>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let ink = inks.add(Ink { drama: if real.art { 1.0 } else { DRAMA } });
    commands.spawn((Mesh3d(meshes.add(kit::Shape::sky())), MeshMaterial3d(ink.clone()), NotShadowCaster));
    commands.spawn((
        DirectionalLight { shadow_maps_enabled: true, ..default() },
        sunlight(real.art, real.southern(&land.0)),
        CascadeShadowConfigBuilder { num_cascades: 4, minimum_distance: 1.0, maximum_distance: 1100.0, first_cascade_far_bound: 70.0, ..default() }.build(),
    ));
    let mut camera = commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { fov: FOV, near: 0.5, far: 20_000.0, ..default() }),
        real.eye.transform(),
        // Colors come out as they were picked. The outlines need the finer alpha channel of HDR.
        Hdr,
        Tonemapping::None,
        Lines { wide: if real.art { 1.6 } else { 1.0 } },
        ShadowFilteringMethod::Hardware2x2,
        Msaa::Off,
        Smaa::default(),
    ));
    let mut target = None;
    if real.shot.is_some() {
        let size = 2.0 * real.screen;
        let mut canvas = Image::new_target_texture(size.x as u32, size.y as u32, TextureFormat::Rgba8UnormSrgb, None);
        canvas.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let canvas = images.add(canvas);
        let place = RenderTarget::Image(ImageRenderTarget { handle: canvas.clone(), scale_factor: 2.0 });
        camera.insert(place.clone());
        target = Some(place);
        commands.insert_resource(Canvas(canvas));
    }
    // The panels have a camera of their own, on top.
    let mut panels = commands.spawn((Camera2d, PrimaryEguiContext, Msaa::Off, Camera {
            order: 1,
            // Wiped clean every frame, then laid over the scene.
            clear_color: ClearColorConfig::Custom(Color::NONE),
            output_mode: CameraOutputMode::Write { blend_state: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING), clear_color: ClearColorConfig::None },
            ..default()
        }));
    if let Some(place) = target {
        panels.insert(place);
    }

    for kit in land.0.surroundings() {
        kit.spawn(&mut commands, &mut meshes, &ink, Home);
    }
    traffic(&mut commands, &mut meshes, &ink, &land.0, Home);
    if real.tour.is_some() {
        land.0.border().spawn(&mut commands, &mut meshes, &ink, ());
    }
    commands.insert_resource(Paper(ink));
}

/// Cars on the main roads.
fn traffic(commands: &mut Commands, meshes: &mut Assets<Mesh>, ink: &Handle<Ink>, land: &Arc<Land>, part: impl Component + Clone) {
    let mut r = kit::Dice(4242);
    let mains: Vec<usize> = (0..land.drives.len()).filter(|&k| land.drives[k].1 && land.drives[k].0.len() > 12).collect();
    for k in 0..90 {
        let Some(&road) = mains.get((r.next() * mains.len() as f32) as usize) else { break };
        let mut kit = Kit::default();
        scene::car(&mut kit, &Lot::new(0.0, 0.0, 4.4, 1.8, 0.0), 0.0, k * 37 + 5);
        for shape in kit.shapes.into_values() {
            let car = Car { land: land.clone(), road, along: r.next(), speed: 11.0 + 7.0 * r.next(), back: k % 2 == 0 };
            commands.spawn((Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(ink.clone()), Transform::default(), car, part.clone()));
        }
    }
}

/// What is drawn: the number of a project on a lot of its own and how it looks, or the plots
/// around the first site.
#[derive(Clone, PartialEq)]
enum Scene {
    Lot(u32, Box<Look>),
    Home(Box<[Look; 2]>),
}

/// Draw the plot again whenever it should look different.
#[allow(clippy::too_many_arguments)]
fn build(
    mut commands: Commands,
    real: Res<Real>,
    land: Res<Ground>,
    paper: Res<Paper>,
    mut meshes: ResMut<Assets<Mesh>>,
    old: Query<Entity, With<Project>>,
    far: Query<Entity, With<Away>>,
    mut home: Query<&mut Visibility, With<Home>>,
    mut shown: Local<Option<Scene>>,
    mut around: Local<Option<Arc<Land>>>,
) {
    let away = real.site.lot.is_some();
    // The land around a lot takes a while to draw and never changes, so it stays while the project moves on.
    let here = real.land.as_ref().filter(|_| away);
    if !match (here, &*around) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (a, b) => a.is_none() && b.is_none(),
    } {
        for e in &far {
            commands.entity(e).despawn();
        }
        if let Some(land) = here {
            for kit in land.surroundings() {
                kit.spawn(&mut commands, &mut meshes, &paper.0, Away);
            }
            traffic(&mut commands, &mut meshes, &paper.0, land, Away);
        }
        *around = here.cloned();
    }
    let scene = if away { Scene::Lot(real.village.number, Box::new(real.look(&real.village))) } else { Scene::Home(Box::new(real.looks())) };
    if shown.as_ref() == Some(&scene) {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    if shown.as_ref().is_none_or(|s| matches!(s, Scene::Lot(..)) != away) {
        for mut v in &mut home {
            *v = if away { Visibility::Hidden } else { Visibility::Inherited };
        }
    }
    let places = match &scene {
        Scene::Lot(_, look) => {
            let here = real.land.as_ref().expect("a lot brings its own ground");
            here.lot(real.site, look).spawn(&mut commands, &mut meshes, &paper.0, Project);
            vec![(&**look, real.site)]
        }
        Scene::Home(looks) => {
            let [look, corner] = &**looks;
            let [school, lot] = Site::all();
            land.0.project(school, look).spawn(&mut commands, &mut meshes, &paper.0, Project);
            land.0.corner(lot, corner).spawn(&mut commands, &mut meshes, &paper.0, Project);
            vec![(look, school), (corner, lot)]
        }
    };
    let mut r = kit::Dice(99);
    for (look, site) in places {
        let warmth = real.holding.projects(&real.village).into_iter().find(|v| v.venture.site.id == site.id).map_or(1.0, |v| v.venture.warmth());
        let let_shops = look.shops.iter().filter(|s| s.is_some()).count();
        let crowd = match look.phase {
            Phase::Done => let_shops as f32 * 2.4 * warmth as f32,
            _ if look.plaza => 24.0,
            _ => 0.0,
        };
        let ground = look.plan.layout(site);
        for k in 0..crowd as u32 {
            let mut kit = Kit::default();
            scene::person(&mut kit, k + 1);
            let mut spot = || {
                let front = ground.shops[ground.shops.len() - 1];
                let l = if r.next() < 0.6 { ground.plaza } else { Lot { at: front.point(0.0, front.deep / 2.0 + 1.2), deep: 1.6, ..front } };
                let p = l.point(l.long * (r.next() - 0.5), l.deep * (r.next() - 0.5));
                Vec2::new(p[0], p[1])
            };
            let (from, to) = (spot(), spot());
            // Nobody walks through a building.
            let to = if from.distance(to) > 60.0 { from + Vec2::new(4.0, 2.0) } else { to };
            for shape in kit.shapes.into_values() {
                commands.spawn((Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(paper.0.clone()), Transform::default(), Walker { from, to, at: r.next(), speed: 0.9 + 0.6 * r.next() }, Project));
            }
        }
    }
    *shown = Some(scene);
}

fn drive(real: Res<Real>, time: Res<Time>, mut cars: Query<(&mut Car, &mut Transform)>) {
    let dt = if real.running { time.delta_secs().min(0.1) } else { 0.0 };
    for (mut c, mut t) in &mut cars {
        let land = c.land.clone();
        let line = &land.drives[c.road].0;
        let length = 8.0 * (line.len() - 1) as f32;
        c.along = (c.along + c.speed * dt / length).fract();
        let s = if c.back { 1.0 - c.along } else { c.along } * (line.len() - 1) as f32;
        let k = (s as usize).min(line.len() - 2);
        let ahead = (line[k + 1] - line[k]).normalize_or(Vec3::X) * if c.back { -1.0 } else { 1.0 };
        let right = ahead.cross(Vec3::Y).normalize_or_zero();
        t.translation = line[k].lerp(line[k + 1], s - k as f32) + right * if land.map.drive_left { -2.4 } else { 2.4 } + Vec3::Y * 0.02;
        t.rotation = Quat::from_rotation_y((-ahead.z).atan2(ahead.x));
    }
}

fn walk(real: Res<Real>, land: Res<Ground>, time: Res<Time>, mut people: Query<(&mut Walker, &mut Transform)>) {
    let dt = if real.running { time.delta_secs().min(0.1) } else { 0.0 };
    for (mut w, mut t) in &mut people {
        w.at = (w.at + dt * w.speed / (2.0 * w.from.distance(w.to)).max(1.0)).fract();
        let (k, d) = if w.at < 0.5 { (2.0 * w.at, w.to - w.from) } else { (2.0 - 2.0 * w.at, w.from - w.to) };
        let p = w.from.lerp(w.to, k);
        t.translation = kit::at([p.x, p.y], real.land.as_ref().unwrap_or(&land.0).surface([p.x, p.y]) + 0.25 + 0.03 * (k * w.from.distance(w.to) * 4.0).sin().abs());
        t.rotation = Quat::from_rotation_y(d.y.atan2(d.x));
    }
}

fn aim(real: Res<Real>, mut camera: Query<&mut Transform, With<Camera3d>>) {
    for mut t in &mut camera {
        let to = real.eye.transform();
        if *t != to {
            *t = to;
        }
    }
}

/// Late in the day, when the light is warm. Lower for the key art, for longer shadows. South of
/// the equator the sun is in the north.
fn sunlight(art: bool, southern: bool) -> Transform {
    Transform::from_xyz(-0.85, if art { 0.40 } else { 0.80 }, if southern { -0.42 } else { 0.42 }).looking_at(Vec3::ZERO, Vec3::Y)
}

/// The next project may be on the other half of the world.
fn sun(real: Res<Real>, land: Res<Ground>, mut lights: Query<&mut Transform, With<DirectionalLight>>) {
    let now = sunlight(real.art, real.southern(&land.0));
    for mut t in &mut lights {
        t.set_if_neq(now);
    }
}

fn windows(mut contexts: EguiContexts, mut real: ResMut<Real>) -> Result {
    if real.art {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    if real.shot.is_none() {
        let window = ctx.viewport_rect().size() * ctx.zoom_factor();
        ctx.set_zoom_factor(real.settings.zoom(window.into()));
    }
    real.screen = ctx.viewport_rect().size();
    let mut ui = egui::Ui::new(ctx.clone(), "window".into(), egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.viewport_rect()));
    real.draw(&mut ui);
    Ok(())
}

/// Fill the screen or not, as the player likes.
fn frame(real: Res<Real>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    let Ok(mut window) = windows.single_mut() else { return };
    if real.shot.is_none() && real.settings.full_screen != (window.mode != WindowMode::Windowed) {
        window.mode = if real.settings.full_screen { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed };
    }
}

fn pace(real: Res<Real>, mut settings: ResMut<WinitSettings>) {
    let idle = !real.running && real.shot.is_none();
    settings.focused_mode = if idle { UpdateMode::reactive(Duration::from_millis(200)) } else { UpdateMode::Continuous };
    settings.unfocused_mode = if idle { UpdateMode::reactive_low_power(Duration::from_secs(1)) } else { UpdateMode::Continuous };
}

/// However the game is left, nothing since the last save is lost. Bevy only decides to stop at the end
/// of a frame, once the last window is closed, so this has to come after that.
fn save_at_the_end(app: &mut App) {
    let save = |mut real: ResMut<Real>, mut exit: MessageReader<AppExit>| {
        if exit.read().next().is_some() {
            real.save_now();
        }
    };
    app.add_systems(Last, save.in_set(OnAppExitSystems));
}

/// Quit, or go to the other half of the game.
fn leave(mut real: ResMut<Real>, mut exit: MessageWriter<AppExit>) {
    if real.menus.wants_to_quit() {
        exit.write(AppExit::Success);
        return;
    }
    let Some(args) = real.leave.take() else { return };
    match super::start_again(&args) {
        Ok(()) => drop(exit.write(AppExit::Success)),
        Err(e) => real.status = format!("Could not switch: {e}"),
    }
}

fn take_picture(mut commands: Commands, mut real: ResMut<Real>, canvas: Option<Res<Canvas>>) {
    let (Some((_, frames)), Some(canvas)) = (&mut real.shot, canvas) else { return };
    if *frames > 0 {
        *frames -= 1;
        if *frames == 0 {
            commands.spawn(Readback::texture(canvas.0.clone())).observe(|picture: On<ReadbackComplete>, mut real: ResMut<Real>, mut exit: MessageWriter<AppExit>| {
                if let Some((path, _)) = real.shot.take() {
                    super::save_png(&path, &picture.data, real.screen);
                    exit.write(AppExit::Success);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use life_towers::city::{City, Lot, LotUse};

    /// A place to build on a lot that does not exist, because the real list may not be shared.
    pub fn lot(used_for: LotUse) -> Lot {
        let site = Site::deep_creek();
        let data = CityData::named(&site.city).unwrap();
        let at = data.local(site.at);
        let ring = vec![[0.0, 9.0], [70.0, 9.0], [70.0, 105.0], [0.0, 105.0]];
        Lot { id: format!("{used_for:?}"), key: 3, used_for, hectares: 0.672, at, zone: data.zone_at(at), ring, streets: vec![("Test St".into(), vec![[-200.0, 0.0], [200.0, 0.0]])], taken: None }
    }

    pub fn made_up(used_for: LotUse) -> Site {
        let slug = &Site::deep_creek().city;
        Site::on_lot(slug, &City::new(CityData::named(slug).unwrap(), 1), &lot(used_for)).unwrap()
    }

    #[test]
    fn the_clock_keeps_time_on_a_fast_screen() {
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), Real::new(Options { seed: Some(5), ..Default::default() }));
        h.run_steps(3);
        (h.state_mut().running, h.state_mut().speed) = (true, 30.0);
        let mut a_second_from = |start: f64| {
            for frame in 0..=240 {
                h.input_mut().time = Some(start + frame as f64 / 240.0);
                h.step();
            }
            h.state().village.world.tick
        };
        let before = a_second_from(10.0);
        let days = a_second_from(11.0) - before;
        assert!((29..=31).contains(&days), "{days} days in a second");
    }
}
