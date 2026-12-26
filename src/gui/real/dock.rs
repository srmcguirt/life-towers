//! The dock along the bottom, in three groups: build, manage, look. One panel is open at a time,
//! and everything else stays out of the way of the map.

use bevy_egui::egui::{self, Align2, Area, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Key, Margin, Pos2, Rect, RichText, Sense, Shadow, Stroke, StrokeKind, TextStyle, pos2, vec2};
use life_towers::history::Phase;
use life_towers::site::map::{Lot, Point};
use life_towers::site::{Account, Plan, Stage, usd};

use super::screens::{grey, money, show_notes, title};
use super::settings::Names;
use super::{Eye, FOV, Real, kit, layout, partners, scene};

pub const INK: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
pub const GREY: Color32 = Color32::from_rgb(0x57, 0x57, 0x57);
pub const LIME: Color32 = Color32::from_rgb(0xc8, 0xf0, 0x35);
pub const YELLOW: Color32 = Color32::from_rgb(0xff, 0xd2, 0x1e);
pub const SKY: Color32 = Color32::from_rgb(0x6c, 0xcb, 0xf5);
pub const RED: Color32 = Color32::from_rgb(0xc4, 0x16, 0x1c);
pub const GREEN: Color32 = Color32::from_rgb(0x1f, 0x9d, 0x45);
/// Dark enough to read on white.
pub const WARN: Color32 = Color32::from_rgb(0x99, 0x4f, 0x00);
/// The empty part of a bar.
pub const BAR: Color32 = Color32::from_rgb(0xe4, 0xe0, 0xd2);
const NEW: Color32 = Color32::from_rgb(0x5b, 0xe3, 0x6a);

/// Room the dock and its labels take at the bottom.
pub const DOCK: f32 = 132.0;
pub const TOP: f32 = 88.0;
const BUTTON: egui::Vec2 = vec2(78.0, 66.0);
const LEFT: f32 = 196.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Shops,
    Homes,
    Outdoors,
    Improve,
    Tenants,
    Money,
    Neighbors,
    Map,
    City,
    Results,
}

impl Tab {
    pub const ALL: [Tab; 10] = [Tab::Shops, Tab::Homes, Tab::Outdoors, Tab::Improve, Tab::Tenants, Tab::Money, Tab::Neighbors, Tab::Map, Tab::City, Tab::Results];

    pub fn from_name(name: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(name))
    }

    pub fn name(self) -> &'static str {
        ["Shops", "Homes", "Outdoors", "Improve", "Tenants", "Money", "Neighbors", "Map", "City", "Results"][self as usize]
    }

    /// Buttons that change what stands on the land.
    fn builds(self) -> bool {
        self as usize <= Tab::Improve as usize
    }
}

const GROUPS: [(&str, Color32, &[Tab]); 3] = [
    ("BUILD", YELLOW, &[Tab::Shops, Tab::Homes, Tab::Outdoors, Tab::Improve]),
    ("MANAGE", Color32::WHITE, &[Tab::Tenants, Tab::Money, Tab::Neighbors]),
    ("LOOK", SKY, &[Tab::Map, Tab::City, Tab::Results]),
];
const KEYS: [Key; 10] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::Num0];

/// Ways to color the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Rent,
    Empty,
    Homes,
    Paths,
}

impl Layer {
    pub const ALL: [(Layer, &str); 4] = [(Layer::Rent, "Rent"), (Layer::Empty, "Empty shops"), (Layer::Homes, "Homes"), (Layer::Paths, "Paths")];

    pub fn from_name(name: &str) -> Option<Layer> {
        Layer::ALL.into_iter().find(|l| format!("{:?}", l.0).eq_ignore_ascii_case(name)).map(|l| l.0)
    }
}

/// Fonts and colors. The fonts are there from the next frame on.
fn dress(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, data) in [
        ("body", include_bytes!("../../../assets/fonts/Barlow-Medium.ttf").as_slice()),
        ("bold", include_bytes!("../../../assets/fonts/Barlow-SemiBold.ttf").as_slice()),
        ("head", include_bytes!("../../../assets/fonts/BarlowCondensed-SemiBold.ttf").as_slice()),
    ] {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(data).into());
        // Signs these fonts lack come from the usual ones.
        let mut family = vec![name.to_owned()];
        family.extend(fonts.families[&FontFamily::Proportional].iter().filter(|f| *f != "body").cloned());
        fonts.families.insert(if name == "body" { FontFamily::Proportional } else { FontFamily::Name(name.into()) }, family);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.style_mut_of(egui::Theme::Light, |s| {
        let size = |n| FontId::proportional(n);
        s.text_styles = [(TextStyle::Body, size(16.0)), (TextStyle::Button, size(16.0)), (TextStyle::Small, size(14.0)), (TextStyle::Heading, FontId::new(26.0, head())), (TextStyle::Monospace, FontId::monospace(14.0))].into();
        s.spacing.button_padding = vec2(12.0, 7.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.slider_width = 130.0;
        let v = &mut s.visuals;
        v.panel_fill = Color32::WHITE;
        v.window_fill = Color32::WHITE;
        v.window_stroke = Stroke::new(3.0, INK);
        v.selection.bg_fill = LIME;
        v.selection.stroke = Stroke::new(2.0, INK);
        for (w, fill) in [(&mut v.widgets.inactive, Color32::WHITE), (&mut v.widgets.hovered, Color32::from_rgb(0xf4, 0xf8, 0xda)), (&mut v.widgets.active, LIME), (&mut v.widgets.open, Color32::WHITE)] {
            w.bg_stroke = Stroke::new(2.0, INK);
            w.fg_stroke = Stroke::new(1.5, INK);
            (w.bg_fill, w.weak_bg_fill) = (fill, fill);
            w.corner_radius = CornerRadius::same(4);
            w.expansion = 0.0;
        }
        // The track of a slider, filled up to its knob.
        v.widgets.inactive.bg_fill = BAR;
        v.slider_trailing_fill = true;
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    });
}

pub fn head() -> FontFamily {
    FontFamily::Name("head".into())
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// A white card with a hard outline and shadow.
pub fn card() -> Frame {
    Frame::new().fill(Color32::WHITE).stroke(Stroke::new(3.0, INK)).corner_radius(6).inner_margin(Margin::same(14)).shadow(Shadow { offset: [5, 6], blur: 0, spread: 0, color: INK })
}

/// The button that a panel is about.
pub fn main(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).font(bold(16.0)).color(INK)).fill(LIME).min_size(vec2(0.0, 38.0))
}

#[derive(Clone, Copy)]
enum Icon {
    Tab(Tab),
    Bank,
    Bang,
    Play,
    Pause,
    Menu,
    Left,
    Right,
}

/// Simple line drawings on a grid of 26 by 26.
fn icon(p: &egui::Painter, at: Pos2, size: f32, what: Icon, color: Color32) {
    let k = size / 26.0;
    let q = |x: f32, y: f32| at + vec2(x - 13.0, y - 13.0) * k;
    let pen = Stroke::new(2.2 * k, color);
    let line = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::line(pts.iter().map(|&(x, y)| q(x, y)).collect(), pen));
    };
    let ring = |x: f32, y: f32, r: f32| {
        p.circle_stroke(q(x, y), r * k, pen);
    };
    let bow = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        p.add(egui::Shape::line((0..=12).map(|i| (from + (to - from) * i as f32 / 12.0).to_radians()).map(|a| q(x + r * a.cos(), y + r * a.sin())).collect(), pen));
    };
    match what {
        Icon::Tab(Tab::Shops) => {
            line(&[(4.0, 12.0), (4.0, 22.0), (22.0, 22.0), (22.0, 12.0)]);
            line(&[(2.0, 11.0), (4.0, 4.0), (22.0, 4.0), (24.0, 11.0), (2.0, 11.0)]);
            line(&[(9.3, 4.0), (9.0, 11.0)]);
            line(&[(16.7, 4.0), (17.0, 11.0)]);
        }
        Icon::Tab(Tab::Homes) => {
            line(&[(3.0, 13.0), (13.0, 4.0), (23.0, 13.0)]);
            line(&[(6.0, 11.0), (6.0, 22.0), (20.0, 22.0), (20.0, 11.0)]);
            line(&[(11.0, 22.0), (11.0, 16.0), (15.0, 16.0), (15.0, 22.0)]);
        }
        Icon::Tab(Tab::Outdoors) => {
            ring(9.0, 9.0, 5.5);
            line(&[(9.0, 10.0), (9.0, 22.0)]);
            line(&[(16.0, 13.0), (24.0, 13.0)]);
            line(&[(15.0, 17.0), (25.0, 17.0)]);
            line(&[(17.0, 17.0), (17.0, 22.0)]);
            line(&[(23.0, 17.0), (23.0, 22.0)]);
        }
        Icon::Tab(Tab::Improve) => {
            line(&[(4.0, 22.0), (15.0, 11.0)]);
            line(&[(11.0, 7.0), (16.0, 3.0), (23.0, 10.0), (19.0, 15.0), (11.0, 7.0)]);
        }
        Icon::Tab(Tab::Tenants) => {
            ring(8.0, 13.0, 5.0);
            line(&[(13.0, 13.0), (24.0, 13.0), (24.0, 18.0)]);
            line(&[(19.0, 13.0), (19.0, 17.0)]);
        }
        Icon::Tab(Tab::Money) => {
            line(&[(3.0, 6.0), (23.0, 6.0), (23.0, 20.0), (3.0, 20.0), (3.0, 6.0)]);
            ring(13.0, 13.0, 3.2);
        }
        Icon::Tab(Tab::Neighbors) => {
            ring(9.0, 8.5, 3.6);
            bow(9.0, 22.0, 6.5, 180.0, 360.0);
            ring(18.5, 8.0, 2.6);
            bow(18.5, 19.0, 5.0, 250.0, 360.0);
        }
        Icon::Tab(Tab::Map) => {
            line(&[(13.0, 4.0), (24.0, 10.0), (13.0, 16.0), (2.0, 10.0), (13.0, 4.0)]);
            line(&[(3.0, 15.5), (13.0, 21.0), (23.0, 15.5)]);
        }
        Icon::Tab(Tab::City) => {
            line(&[(2.0, 22.0), (24.0, 22.0)]);
            line(&[(3.5, 22.0), (3.5, 11.0), (9.0, 11.0)]);
            line(&[(9.0, 22.0), (9.0, 4.0), (17.0, 4.0), (17.0, 22.0)]);
            line(&[(17.0, 14.0), (22.5, 14.0), (22.5, 22.0)]);
            line(&[(13.0, 8.0), (13.0, 10.0)]);
            line(&[(13.0, 14.0), (13.0, 16.0)]);
        }
        Icon::Tab(Tab::Results) => {
            line(&[(4.0, 4.0), (4.0, 22.0), (23.0, 22.0)]);
            line(&[(9.0, 18.0), (9.0, 13.0)]);
            line(&[(14.0, 18.0), (14.0, 8.0)]);
            line(&[(19.0, 18.0), (19.0, 11.0)]);
        }
        Icon::Bank => {
            line(&[(3.0, 10.0), (13.0, 4.0), (23.0, 10.0), (3.0, 10.0)]);
            for x in [6.0, 11.0, 15.0, 20.0] {
                line(&[(x, 10.0), (x, 19.0)]);
            }
            line(&[(3.0, 21.0), (23.0, 21.0)]);
        }
        Icon::Bang => {
            p.line_segment([q(13.0, 5.0), q(13.0, 14.5)], Stroke::new(3.6 * k, color));
            p.circle_filled(q(13.0, 20.0), 2.2 * k, color);
        }
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(vec![q(8.0, 4.0), q(21.0, 13.0), q(8.0, 22.0)], color, Stroke::NONE));
        }
        Icon::Pause => {
            for x in [9.0, 17.0] {
                p.line_segment([q(x, 5.0), q(x, 21.0)], Stroke::new(4.0 * k, color));
            }
        }
        Icon::Menu => {
            for y in [7.0, 13.0, 19.0] {
                line(&[(4.0, y), (22.0, y)]);
            }
        }
        Icon::Left | Icon::Right => {
            let s = if matches!(what, Icon::Left) { 1.0 } else { -1.0 };
            p.add(egui::Shape::line((0..=14).map(|i| (-90.0 + s * (-60.0 + 18.0 * i as f32)).to_radians()).map(|a: f32| q(13.0 + 8.0 * a.cos(), 14.0 + 8.0 * a.sin())).collect(), pen));
            let a = (-90.0 - 60.0 * s).to_radians();
            let (x, y) = (13.0 + 8.0 * a.cos(), 14.0 + 8.0 * a.sin());
            line(&[(x, y - 6.0), (x, y), (x + 6.0 * s, y)]);
        }
    }
}

/// A flat button with a picture, and a name for screen readers.
fn picture(ui: &mut egui::Ui, size: egui::Vec2, what: Icon, name: &str) -> egui::Response {
    let (r, rect) = named(ui, size, name, true);
    if r.hovered() {
        ui.painter().rect_filled(rect, 4.0, Color32::from_black_alpha(18));
    }
    icon(ui.painter(), rect.center(), 24.0, what, INK);
    r
}

fn named(ui: &mut egui::Ui, size: egui::Vec2, name: &str, enabled: bool) -> (egui::Response, Rect) {
    let (rect, r) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let label = name.to_owned();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &label));
    (r, rect)
}

fn number(p: &egui::Painter, at: Pos2, n: usize) {
    p.circle(at, 10.5, RED, Stroke::new(2.0, INK));
    p.text(at, Align2::CENTER_CENTER, n, bold(13.0), Color32::WHITE);
}

/// What has to be right before something is built.
pub fn tick(ui: &mut egui::Ui, ok: bool, text: String) {
    ui.horizontal(|ui| {
        let (r, p) = ui.allocate_painter(vec2(20.0, 20.0), Sense::hover());
        let c = r.rect.center();
        p.circle_filled(c, 9.5, if ok { GREEN } else { RED });
        let pen = Stroke::new(2.4, Color32::WHITE);
        if ok {
            p.add(egui::Shape::line(vec![c + vec2(-4.5, 0.5), c + vec2(-1.2, 3.8), c + vec2(4.8, -3.4)], pen));
        } else {
            p.line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], pen);
            p.line_segment([c + vec2(3.5, -3.5), c + vec2(-3.5, 3.5)], pen);
        }
        ui.label(text);
    });
}

fn float<R>(ctx: &egui::Context, name: &str, at: Pos2, pivot: Align2, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    Area::new(Id::new(name)).order(egui::Order::Middle).pivot(pivot).fixed_pos(at).fade_in(false).constrain(false).default_size(ctx.content_rect().size()).show(ctx, add)
}

fn chip(ui: &mut egui::Ui, color: Color32, text: impl Into<String>) {
    ui.horizontal(|ui| {
        let (r, p) = ui.allocate_painter(vec2(18.0, 18.0), Sense::hover());
        p.rect(r.rect.shrink(1.0), 0.0, color, Stroke::new(2.0, INK), StrokeKind::Inside);
        ui.label(text.into());
    });
}

/// Months of 30 days, rounded up.
pub fn months(days: u32) -> String {
    match days.div_ceil(30) {
        1 => "1 month".to_owned(),
        n => format!("{n} months"),
    }
}

impl Real {
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.dressed {
            dress(&ctx);
            self.dressed = true;
            ctx.request_repaint();
            return;
        }
        show_notes(&ctx, self.settings.notes);
        self.advance(&ctx);
        self.save_along(&ctx);
        if self.draw_menus(ui) {
            return;
        }
        if let Some(tour) = &self.tour {
            let text = format!("{}: only the map so far. The yellow line is an empty lot of {:.1} acres.", tour.name, tour.plot / 4046.86);
            let screen = ui.max_rect();
            self.view(ui, screen);
            self.compass(&ctx, screen);
            float(&ctx, "tour", pos2(screen.right() - 16.0, screen.bottom() - 20.0), Align2::RIGHT_BOTTOM, |ui| {
                card().show(ui, |ui| {
                    ui.set_max_width(620.0);
                    ui.label(&text);
                    if ui.button("Back to the menu").clicked() {
                        self.leave = Some(Vec::new());
                    }
                });
            });
            return;
        }
        self.keys(&ctx);
        if let Some(news) = self.town.news(&ctx, &mut self.holding, &self.village) {
            self.status = news;
        }
        if self.status != self.said.0 {
            let until = ctx.input(|i| i.time) + 9.0;
            self.said = (self.status.clone(), until);
        }
        let screen = ui.max_rect();
        self.view(ui, screen);
        self.clock(&ctx);
        self.purse(&ctx, screen);
        self.middle(&ctx, screen);
        if self.listing {
            self.projects_card(&ctx, screen);
        } else if !self.paged() {
            self.waiting(&ctx, screen);
        }
        if self.town.open {
            self.look_for_work();
        }
        if let Some(site) = self.town.draw(&ctx, &mut self.holding, &self.village, &self.work.offers) {
            self.town.open = false;
            self.buy(site);
        }
        if let Some(pick) = self.town.asked.take() {
            (self.town.open, self.work.open, self.work.pick) = (false, true, Some(pick));
        }
        self.work_page(&ctx);
        self.compass(&ctx, screen);
        if self.placing.is_some() {
            self.place(&ctx, screen);
        } else {
            self.dock(&ctx, screen);
            // The map of the city and the page about work for others need the room.
            if !self.paged() {
                self.panel(&ctx, screen);
            }
        }
    }

    /// Is something open that takes up most of the screen?
    fn paged(&self) -> bool {
        self.town.open || self.work.open
    }

    pub fn open_tab(&mut self, tab: Tab) {
        self.placing = None;
        let mapped = self.paged();
        (self.town.open, self.work.open) = (false, false);
        if self.tab == Some(tab) && !mapped {
            (self.tab, self.layer) = (None, None);
            return;
        }
        let open = self.village.venture.stage == Stage::Open;
        self.tab = Some(tab);
        self.sure = false;
        self.layer = match tab {
            Tab::Tenants if open => Some(Layer::Rent),
            Tab::Improve if open => Some(Layer::Empty),
            _ => None,
        };
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        if pressed(Key::Space) && !self.over() {
            self.running = !self.running;
        }
        for (k, tab) in KEYS.into_iter().zip(Tab::ALL) {
            if pressed(k) && self.can_open(tab) {
                self.open_tab(tab);
            }
        }
        if pressed(Key::Escape) {
            if self.tab.is_none() && self.layer.is_none() && self.placing.is_none() && !self.listing && !self.paged() {
                self.pause();
            }
            (self.tab, self.layer, self.placing, self.listing) = (None, None, None, false);
            (self.town.open, self.work.open) = (false, false);
        }
        for (k, by) in [(Key::Q, 90.0), (Key::E, -90.0)] {
            if pressed(k) {
                self.goal.turn += by;
            }
        }
    }

    /// Nothing is built while the bank waits for its money, or when the project is over.
    fn can_open(&self, tab: Tab) -> bool {
        let v = &self.village.venture;
        !tab.builds() || v.trouble.is_none() && v.stage < Stage::Sold
    }

    // ---- along the top --------------------------------------------------------

    fn clock(&mut self, ctx: &egui::Context) {
        let over = self.over();
        let others = self.others_waiting();
        float(ctx, "clock", pos2(16.0, 16.0), Align2::LEFT_TOP, |ui| {
            card().inner_margin(Margin::same(0)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (r, rect) = named(ui, vec2(52.0, 52.0), if self.running { "Pause" } else { "Run" }, !over);
                    ui.painter().rect_filled(rect, CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 }, LIME);
                    icon(ui.painter(), rect.center(), 26.0, if self.running { Icon::Pause } else { Icon::Play }, INK);
                    if r.clicked() {
                        self.running = !self.running;
                    }
                    ui.add_space(12.0);
                    let site = ui.scope(|ui| fact(ui, &format!("{}  \u{23f7}", self.site.name), self.village.venture.date().to_string(), INK)).response;
                    let site = ui.interact(site.rect, ui.id().with("projects"), Sense::click());
                    site.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Your projects"));
                    if others > 0 {
                        ui.add_space(8.0);
                        let (r, p) = ui.allocate_painter(vec2(24.0, 52.0), Sense::hover());
                        number(&p, r.rect.center(), others);
                    }
                    if site.on_hover_text("Your other projects, and land for sale").clicked() {
                        self.listing = !self.listing;
                    }
                    ui.add_space(12.0);
                    let name = |s: f32| super::screens::SPEEDS.iter().find(|x| x.1 == s).map_or("1 day", |x| x.0);
                    egui::ComboBox::from_id_salt("speed").selected_text(format!("{} a second", name(self.speed))).width(150.0).show_ui(ui, |ui| {
                        for (name, speed) in super::screens::SPEEDS {
                            ui.selectable_value(&mut self.speed, speed, format!("{name} a second"));
                        }
                    });
                    ui.add_space(12.0);
                });
            });
            if let Some(why) = self.no_land() {
                ui.add_space(2.0);
                Frame::new().fill(Color32::from_white_alpha(225)).inner_margin(Margin::symmetric(6, 1)).show(ui, |ui| ui.label(RichText::new(why).small()));
            }
        });
    }

    fn purse(&mut self, ctx: &egui::Context, screen: Rect) {
        float(ctx, "purse", pos2(screen.right() - 20.0, 16.0), Align2::RIGHT_TOP, |ui| {
            card().inner_margin(Margin::symmetric(12, 0)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(52.0);
                    let v = &self.village.venture;
                    fact(ui, "Your cash", money(v.balance(Account::Holding)), INK);
                    ui.add_space(8.0);
                    let phase = self.village.world.cycle.phase;
                    fact(ui, "Economy", phase.name().to_owned(), if phase == Phase::Recession { WARN } else { INK });
                    ui.add_space(4.0);
                    if picture(ui, vec2(40.0, 44.0), Icon::Menu, "Menu").clicked() {
                        self.pause();
                    }
                });
            });
        });
    }

    /// Today or finished, and whatever was just said.
    fn middle(&mut self, ctx: &egui::Context, screen: Rect) {
        let narrow = screen.width() < 1300.0;
        let mut y = if narrow { TOP } else { 16.0 };
        if self.village.venture.stage < Stage::Open {
            let r = float(ctx, "today", pos2(screen.center().x, y), Align2::CENTER_TOP, |ui| {
                card().inner_margin(Margin::same(6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.preview, false, "Today");
                        ui.selectable_value(&mut self.preview, true, "Finished").on_hover_text("What this plan would build.");
                    });
                });
            });
            y = r.response.rect.bottom() + 12.0;
        }
        let left = self.said.1 - ctx.input(|i| i.time);
        if left > 0.0 && !self.said.0.is_empty() {
            float(ctx, "said", pos2(screen.center().x, y), Align2::CENTER_TOP, |ui| {
                card().inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.add(egui::Label::new(&self.said.0).wrap());
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.min(1.0)));
        }
    }

    // ---- what needs the player --------------------------------------------------

    fn waiting(&mut self, ctx: &egui::Context, screen: Rect) {
        let v = &self.village.venture;
        let at = pos2(16.0, 116.0);
        if v.stage != Stage::Open || v.trouble.is_some() || self.just_opened() {
            let high = screen.height() - at.y - DOCK - 24.0;
            float(ctx, "next", at, Align2::LEFT_TOP, |ui| {
                let red = Stroke::new(3.0, if self.village.venture.trouble.is_some() { RED } else { INK });
                card().stroke(red).show(ui, |ui| {
                    ui.set_width(300.0);
                    egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).show(ui, |ui| self.next_step(ui));
                });
            });
            return;
        }
        let mut list: Vec<(String, Color32, Tab)> = Vec::new();
        let w = &self.village.world;
        let p = w.portfolio();
        let taught = self.village.classroom().map_or(0, |v| w.bays_of(v) as u32);
        let empty = p.suites - p.let_suites - taught;
        if v.wasted() > 0.0 {
            list.push(("Too little time for this place".into(), YELLOW, Tab::Tenants));
        }
        // A manager deals with them.
        if let Some(o) = self.village.owners.as_ref().filter(|_| v.managed().is_none()) {
            list.push((partners::waiting(o.people.len()), Color32::WHITE, Tab::Tenants));
        }
        if !w.letting_agent && !w.applicants.is_empty() {
            let n = w.applicants.len();
            list.push((if n == 1 { "Somebody wants a shop".into() } else { format!("{n} businesses want a shop") }, Color32::WHITE, Tab::Tenants));
        } else if empty > 0 {
            list.push((if empty == 1 { "A shop is empty".into() } else { format!("{empty} shops are empty") }, Color32::WHITE, Tab::Tenants));
        }
        if self.loan_due_soon()
            && let Some(due) = v.next_due()
        {
            list.push((format!("Building loan due in {}", months(due.saturating_sub(v.day))), YELLOW, Tab::Money));
        }
        if v.monthly_gap() > 0 {
            list.push(("Rent does not cover the loan".into(), YELLOW, Tab::Money));
        } else if self.swap_ready() {
            list.push(("A long-term loan is ready".into(), Color32::WHITE, Tab::Money));
        }
        if self.due_soon() > 0 {
            list.push(("A promise is due soon".into(), YELLOW, Tab::Neighbors));
        }
        if w.cycle.phase == Phase::Recession {
            list.push(("Recession: shops fill slowly".into(), YELLOW, Tab::City));
        }
        let mut go = None;
        float(ctx, "alerts", at, Align2::LEFT_TOP, |ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            for (text, color, tab) in list {
                let r = card().fill(color).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, p) = ui.allocate_painter(vec2(26.0, 26.0), Sense::hover());
                        p.circle_filled(r.rect.center(), 12.0, RED);
                        icon(&p, r.rect.center(), 18.0, Icon::Bang, Color32::WHITE);
                        ui.add(egui::Label::new(RichText::new(&text).font(bold(15.0))).selectable(false));
                        ui.add_space(4.0);
                    });
                });
                let r = ui.interact(r.response.rect, ui.id().with(&text), Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &text));
                if r.clicked() {
                    go = Some(tab);
                }
            }
        });
        if let Some(tab) = go.filter(|t| self.tab != Some(*t)) {
            self.open_tab(tab);
        }
    }

    /// Could the building loan be swapped for a long-term one today?
    fn swap_ready(&self) -> bool {
        let v = &self.village.venture;
        v.can_refinance() && v.short_of_new_loan() == 0
    }

    // ---- along the bottom ---------------------------------------------------------

    fn compass(&mut self, ctx: &egui::Context, screen: Rect) {
        float(ctx, "compass", pos2(16.0, screen.bottom() - 20.0), Align2::LEFT_BOTTOM, |ui| {
            card().inner_margin(Margin::same(4)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if picture(ui, vec2(46.0, 50.0), Icon::Left, "Turn the map left").clicked() {
                        self.goal.turn += 90.0;
                    }
                    let (r, rect) = named(ui, vec2(50.0, 50.0), "See the whole site", true);
                    let (p, c) = (ui.painter(), rect.center());
                    p.circle(c, 21.0, Color32::from_rgb(0xff, 0xf3, 0xc2), Stroke::new(2.5, INK));
                    // The red end points north.
                    let t = -self.eye.turn.to_radians();
                    let (n, s) = (vec2(t.sin(), -t.cos()), vec2(t.cos(), t.sin()));
                    for (d, color) in [(n, RED), (-n, Color32::WHITE)] {
                        p.add(egui::Shape::convex_polygon(vec![c + d * 16.0, c + s * 5.0, c - s * 5.0], color, Stroke::new(1.5, INK)));
                    }
                    if r.on_hover_text("Back to the whole site").clicked() {
                        self.goal = Eye::over(self.site);
                        if let Some(tour) = &self.tour {
                            self.goal.focus.y = tour.ground;
                        }
                    }
                    if picture(ui, vec2(46.0, 50.0), Icon::Right, "Turn the map right").clicked() {
                        self.goal.turn -= 90.0;
                    }
                });
            });
        });
    }

    fn badge(&self, tab: Tab) -> usize {
        let v = &self.village.venture;
        let w = &self.village.world;
        match tab {
            Tab::Tenants if v.stage == Stage::Open => {
                let p = w.portfolio();
                let new = self.village.owners.as_ref().filter(|_| v.managed().is_none()).map_or(0, |o| o.people.len());
                new + if w.letting_agent { (p.suites - p.let_suites) as usize } else { w.applicants.len() + w.renewals.iter().filter(|r| r.answer == life_towers::Answer::Pending).count() }
            }
            Tab::Neighbors if v.stage == Stage::Open => self.due_soon(),
            Tab::Money => (v.trouble.is_some() || self.swap_ready() || v.stage == Stage::Ready) as usize,
            _ => 0,
        }
    }

    fn dock(&mut self, ctx: &egui::Context, screen: Rect) {
        let mut go = None;
        float(ctx, "dock", pos2(LEFT, screen.bottom() - 20.0), Align2::LEFT_BOTTOM, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                for (name, color, tabs) in GROUPS {
                    let r = card().fill(color).inner_margin(Margin::same(3)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for &tab in tabs {
                                let on = self.can_open(tab);
                                let (r, rect) = named(ui, BUTTON, tab.name(), on);
                                let p = ui.painter();
                                if self.tab == Some(tab) && !self.paged() {
                                    p.rect_filled(rect, 4.0, LIME);
                                } else if r.hovered() && on {
                                    p.rect_filled(rect, 4.0, Color32::from_black_alpha(20));
                                }
                                let ink = if on { INK } else { INK.gamma_multiply(0.35) };
                                icon(p, rect.center() - vec2(0.0, 9.0), 27.0, Icon::Tab(tab), ink);
                                p.text(pos2(rect.center().x, rect.bottom() - 13.0), Align2::CENTER_CENTER, tab.name(), bold(14.5), ink);
                                p.text(rect.left_top() + vec2(9.0, 10.0), Align2::CENTER_CENTER, (tab as usize + 1) % 10, FontId::proportional(12.0), ink);
                                let n = self.badge(tab);
                                if n > 0 {
                                    number(p, rect.right_top() + vec2(-15.0, 13.0), n);
                                }
                                if r.clicked() {
                                    go = Some(tab);
                                }
                            }
                        });
                    });
                    // The group's name sits on top of it, like a folder's.
                    let at = r.response.rect.left_top();
                    let g = ui.painter().layout_no_wrap(name.to_owned(), FontId::new(16.0, head()), color);
                    let tag = Rect::from_min_max(at - vec2(0.0, 22.0), at + vec2(g.size().x + 22.0, 2.0));
                    let p = ui.painter().with_clip_rect(tag.expand(2.0));
                    p.rect_filled(tag, CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, INK);
                    p.galley(tag.min + vec2(11.0, 2.0), g, color);
                }
            });
        });
        if let Some(tab) = go {
            self.open_tab(tab);
        }
    }

    // ---- the open panel --------------------------------------------------------------

    fn panel(&mut self, ctx: &egui::Context, screen: Rect) {
        let Some(tab) = self.tab.filter(|t| self.can_open(*t)) else { return };
        let v = &self.village.venture;
        let cards = v.stage == Stage::Open && matches!(tab, Tab::Shops | Tab::Homes | Tab::Outdoors);
        let (at, pivot, wide) = if cards || tab == Tab::Map { (pos2(LEFT, screen.bottom() - DOCK), Align2::LEFT_BOTTOM, 700.0) } else { (pos2(screen.right() - 20.0, TOP), Align2::RIGHT_TOP, 410.0) };
        let mut shut = false;
        // Each panel keeps its own size, or a small one would open at the size of the last.
        float(ctx, &format!("panel {}", tab.name()), at, pivot, |ui| {
            card().show(ui, |ui| {
                ui.set_width(wide);
                ui.horizontal(|ui| {
                    ui.heading(match tab {
                        Tab::Map => "Color the map by",
                        Tab::Homes => "Homes to sell",
                        t => t.name(),
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (r, rect) = named(ui, vec2(30.0, 30.0), "Close", true);
                        let (c, pen) = (rect.center(), Stroke::new(2.4, INK));
                        ui.painter().line_segment([c - vec2(6.0, 6.0), c + vec2(6.0, 6.0)], pen);
                        ui.painter().line_segment([c + vec2(-6.0, 6.0), c + vec2(6.0, -6.0)], pen);
                        shut = r.clicked();
                    });
                });
                let high = screen.height() - TOP - DOCK - 90.0;
                egui::ScrollArea::vertical().id_salt(tab.name()).max_height(high).min_scrolled_height(high).show(ui, |ui| match tab {
                    Tab::Shops => self.shops_tab(ui),
                    Tab::Homes => self.homes_tab(ui),
                    Tab::Outdoors => self.outdoors_tab(ui),
                    Tab::Improve => self.improve_tab(ui),
                    Tab::Tenants => self.tenants_tab(ui),
                    Tab::Money => self.money_tab(ui),
                    Tab::Neighbors => self.neighbors_tab(ui),
                    Tab::Map => self.map_tab(ui),
                    Tab::City => self.city_tab(ui),
                    Tab::Results => self.results_tab(ui),
                });
            });
        });
        if shut {
            (self.tab, self.layer) = (None, None);
        }
    }

    fn map_tab(&mut self, ui: &mut egui::Ui) {
        let built = self.village.venture.opened.is_some();
        ui.horizontal(|ui| {
            for (layer, name) in Layer::ALL {
                let on = self.layer == Some(layer);
                let ready = built || layer == Layer::Paths;
                if ui.add_enabled(ready, egui::Button::new(name).selected(on)).on_disabled_hover_text("When this place is open.").clicked() {
                    self.layer = if on { None } else { Some(layer) };
                }
            }
            let mut on = self.settings.names != Names::Never;
            if ui.checkbox(&mut on, "Names").changed() {
                self.settings.names = if on { Names::Always } else { Names::Never };
                self.settings.save();
            }
        });
        ui.horizontal_wrapped(|ui| match self.layer {
            Some(Layer::Rent) => self.rent_key(ui),
            Some(Layer::Empty) => {
                chip(ui, RED, "Empty");
                chip(ui, BAR, "Let");
            }
            Some(Layer::Homes) => {
                chip(ui, GREEN, "Sold");
                chip(ui, YELLOW, "Waiting for a buyer");
            }
            Some(Layer::Paths) => {
                chip(ui, Color32::from_rgb(0x2f, 0x6b, 0xff), "Roads and parking lanes");
                chip(ui, Color32::from_rgb(0xff, 0x8a, 0x1e), "Sidewalks");
            }
            None => grey(ui, "The map in its own colors."),
        });
        ui.horizontal(|ui| {
            grey(ui, "Go to");
            for (name, eye) in [("Site", Eye::over(self.site)), ("Plaza", Eye::PLAZA), ("Neighborhood", Eye::AREA)] {
                if name == "Plaza" && self.village.number > 0 || name == "Neighborhood" && self.site.lot.is_some() {
                    continue;
                }
                if ui.button(name).clicked() {
                    self.goal = eye;
                }
            }
            grey(ui, "Drag to move, right-drag to turn, scroll to zoom.");
        });
    }

    pub fn rent_key(&self, ui: &mut egui::Ui) {
        let [low, high] = self.rent_steps();
        chip(ui, GREEN, format!("${high:.0} or more"));
        chip(ui, Color32::from_rgb(0x8e, 0xdb, 0x4a), format!("${low:.0} to ${high:.0}"));
        chip(ui, YELLOW, format!("Under ${low:.0}"));
        chip(ui, Color32::WHITE, "Empty");
    }

    /// Rents a square foot that split the village's shops into three groups.
    fn rent_steps(&self) -> [f64; 2] {
        let mut all: Vec<f64> = self.village.shops().into_iter().filter_map(|v| self.rent_of(v)).collect();
        all.sort_by(f64::total_cmp);
        let at = |q: f64| all.get((q * all.len() as f64) as usize).copied().unwrap_or(0.0);
        [at(1.0 / 3.0), at(2.0 / 3.0)]
    }

    fn rent_of(&self, shop: usize) -> Option<f64> {
        let w = &self.village.world;
        w.business_at(shop).map(|i| self.village.per_foot(w.pop.lease[i].rent, w.bays_of(shop)).round())
    }

    pub fn rent_color(&self, shop: usize) -> Color32 {
        let [low, high] = self.rent_steps();
        match self.rent_of(shop) {
            Some(r) if r >= high => GREEN,
            Some(r) if r >= low => Color32::from_rgb(0x8e, 0xdb, 0x4a),
            Some(_) => YELLOW,
            None => Color32::WHITE,
        }
    }

    // ---- choosing a spot ---------------------------------------------------------------

    /// Show the building on the land first. Nothing is paid until the player says so.
    pub fn try_out(&mut self, plan: Plan) {
        self.placing = Some(plan);
        (self.tab, self.layer) = (None, None);
        self.goal = Eye { turn: self.goal.turn, ..Eye::over(self.site) };
        self.running = false;
    }

    fn place(&mut self, ctx: &egui::Context, screen: Rect) {
        let Some(plan) = self.placing else { return };
        let v = &self.village.venture;
        let q = v.quote(plan);
        let (was, will) = (v.plan.layout(self.site), plan.layout(self.site));
        let homes = plan.townhomes - v.plan.townhomes;
        let flats = plan.flat_count(self.site) - v.plan.flat_count(self.site);
        let name = if homes > 0 { format!("Row of {homes} homes") } else if flats > 0 { format!("Shops with {flats} flats above") } else { "New shop building".to_owned() };
        let (mut go, mut stop) = (false, false);
        float(ctx, "place", pos2(LEFT, screen.bottom() - 20.0), Align2::LEFT_BOTTOM, |ui| {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(300.0);
                        ui.heading(name);
                        ui.label(format!("Costs {}. You put in {}. Ready in {}.", money(q.cost), money(q.you), months(q.days)));
                        let brings = if homes > 0 { format!("Sells for about {}.", money(q.sales)) } else { format!("{} a year when all of it is let.", money(q.rent)) };
                        grey(ui, brings);
                        grey(ui, format!("Local support {:+.0} points.", q.support));
                    });
                    ui.vertical(|ui| {
                        ui.set_width(290.0);
                        let new: Vec<Lot> = will.shops.iter().skip(was.shops.len()).chain(will.rows.iter().skip(was.rows.len())).copied().collect();
                        tick(ui, new.iter().all(|l| near(l, |p| will.to_road(p)) < 30.0), "Joins the main road".into());
                        tick(ui, new.iter().all(|l| near(l, |p| will.to_walk(p)) < 1.0), "A sidewalk reaches the doors".into());
                        let need = plan.stalls(self.site);
                        let more = need - v.plan.stalls(self.site);
                        tick(ui, will.stalls.len() as f64 >= need, if homes > 0 { "Each home has a garage".into() } else { format!("Room for the {more:.0} parking spaces it needs") });
                        tick(ui, v.balance(Account::Holding) >= q.you, format!("You have {} in cash", money(v.balance(Account::Holding))));
                    });
                    ui.vertical(|ui| {
                        go = ui.add_sized(vec2(150.0, 40.0), main("Build it")).clicked();
                        stop = ui.add_sized(vec2(150.0, 36.0), egui::Button::new("Cancel")).clicked();
                    });
                });
            });
        });
        if go {
            let r = self.village.venture.add(plan);
            if r.is_ok() {
                self.placing = None;
                // The forecast has to look at the new village.
                self.planned.1 = u32::MAX;
            }
            self.act(r, false);
        }
        if stop {
            self.placing = None;
        }
    }

    // ---- over the scene ------------------------------------------------------------------

    /// Height of the ground, where the map is loaded.
    fn ground(&self, p: Point) -> f32 {
        self.land.as_ref().map_or(0.0, |l| l.surface(p))
    }

    fn spot(&self, p: Point, up: f32) -> Option<Pos2> {
        self.eye.project(kit::at(p, up), self.screen).map(|s| s.0)
    }

    fn flat(&self, ui: &egui::Painter, l: &Lot, up: f32, fill: Color32, pen: Stroke) {
        let c: Option<Vec<Pos2>> = l.corners().iter().map(|&p| self.spot(p, up)).collect();
        if let Some(c) = c {
            ui.add(egui::Shape::convex_polygon(c, fill, pen));
        }
    }

    /// A see-through block where something would stand.
    fn block(&self, p: &egui::Painter, l: &Lot, low: f32, high: f32, color: Color32) {
        let c = l.corners();
        let at = |i: usize, y: f32| self.spot(c[i % 4], y);
        let Some(eye) = Some(self.eye.transform().translation) else { return };
        for i in 0..4 {
            // Only the walls that face the player.
            let (a, b) = (c[i], c[(i + 1) % 4]);
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let out = [mid[0] - l.at[0], mid[1] - l.at[1]];
            if out[0] * (eye.x - mid[0]) + out[1] * (-eye.z - mid[1]) < 0.0 {
                continue;
            }
            if let (Some(a), Some(b), Some(d), Some(e)) = (at(i, low), at(i + 1, low), at(i + 1, high), at(i, high)) {
                p.add(egui::Shape::convex_polygon(vec![a, b, d, e], color.gamma_multiply(0.75), Stroke::new(2.5, INK)));
            }
        }
        self.flat(p, l, high, color.gamma_multiply(0.85), Stroke::new(3.0, INK));
    }

    fn foot(&self, l: &Lot) -> f32 {
        l.corners().iter().map(|&p| self.ground(p)).fold(f32::MIN, f32::max) + 0.12
    }

    fn roof(&self, plan: &Plan, building: usize) -> f32 {
        if building == 0 && plan.keep_school { 13.5 } else { scene::GROUND + 1.6 + if plan.flats_over(building as u32) { scene::UPPER } else { 0.0 } }
    }

    /// The map's colors, the building about to be placed, and the round pieces to press.
    pub fn over_the_scene(&mut self, ui: &mut egui::Ui) {
        let p = ui.painter().clone();
        let v = &self.village.venture;
        let plan = v.plan;
        let ground = plan.layout(self.site);
        if let Some(layer) = self.layer {
            self.colors(&p, layer, &plan);
        }
        if let Some(next) = self.placing {
            let will = next.layout(self.site);
            for l in will.stalls.iter().filter(|s| !ground.stalls.contains(s)) {
                self.flat(&p, l, self.ground(l.at) + 0.3, NEW.gamma_multiply(0.6), Stroke::new(1.0, INK));
            }
            for (k, l) in will.shops.iter().enumerate().skip(ground.shops.len()) {
                let low = self.foot(l);
                self.block(&p, l, low, low + self.roof(&next, k), NEW);
            }
            for l in will.rows.iter().skip(ground.rows.len()) {
                let low = self.foot(l);
                self.block(&p, l, low, low + 8.0, NEW);
            }
            return;
        }
        if let Some(a) = &v.addition {
            let will = a.plan.layout(self.site);
            for l in will.shops.iter().skip(ground.shops.len()).chain(will.rows.iter().skip(ground.rows.len())) {
                let Some(at) = self.spot(l.at, self.foot(l) + 15.0) else { continue };
                let text = if a.permits > 0 { "Permits".to_owned() } else { "Building".to_owned() };
                let g = p.layout_no_wrap(format!("{text}: {} to go", months(a.days_left())), bold(15.0), INK);
                let r = Rect::from_center_size(at, g.size() + vec2(26.0, 14.0));
                p.rect_filled(r.translate(vec2(3.0, 4.0)), 18.0, INK);
                p.rect(r, 18.0, YELLOW, Stroke::new(3.0, INK), StrokeKind::Inside);
                p.galley(r.min + vec2(13.0, 7.0), g, INK);
            }
        }
        if v.stage == Stage::Open && v.trouble.is_none() && self.tab.is_none() && self.eye.far < 900.0 {
            self.pieces(ui, &plan, &ground);
        }
    }

    /// Round pieces standing on the map: the shops, the homes, the neighbors, the bank, and a
    /// shop that needs a tenant.
    fn pieces(&mut self, ui: &mut egui::Ui, plan: &Plan, ground: &life_towers::site::Layout) {
        let up = |l: &Lot, h: f32| (l.at, self.foot(l) + h);
        // On a small lot these two stand on the patio and in the parking lot.
        let (people, bank) = if let Some(lot) = &self.site.lot { (ground.plaza.at, lot.way_in()) } else if self.site.id == "corner-lot" { (ground.plaza.at, ground.stalls[0].at) } else { ([-95.0, 10.0], [-47.0, -36.0]) };
        let mut all = Vec::new();
        if let Some(l) = ground.shops.first() {
            all.push(("The shops", Icon::Tab(Tab::Shops), YELLOW, up(l, self.roof(plan, 0) + 3.0), Tab::Shops));
        }
        if let Some(r) = ground.rows.first() {
            all.push(("The homes", Icon::Tab(Tab::Homes), Color32::from_rgb(0xff, 0x8a, 0x7a), up(r, 11.0), Tab::Homes));
        }
        all.push(("The neighbors", Icon::Tab(Tab::Neighbors), Color32::from_rgb(0xff, 0xa6, 0x3d), (people, self.ground(people) + 8.0), Tab::Neighbors));
        if self.village.venture.debt() > 0 {
            all.push(("The bank", Icon::Bank, SKY, (bank, self.ground(bank) + 3.0), Tab::Money));
        }
        let w = &self.village.world;
        if let Some(&shop) = self.village.shops().iter().find(|&&s| w.business_at(s).is_none()) {
            let (b, f, x) = w.coords(shop);
            let l = ground.shops[b];
            let at = l.point((x as f32 + w.bays_of(shop) as f32 / 2.0) * l.long / 8.0 - l.long / 2.0, 0.0);
            all.push(("An empty shop", Icon::Bang, Color32::WHITE, (at, self.foot(&l) + self.roof(plan, b) + 3.0 * f as f32 + 3.0), Tab::Tenants));
        }
        let mut go = None;
        for (name, what, color, (at, high), tab) in all {
            let Some(foot) = self.spot(at, high) else { continue };
            let c = foot - vec2(0.0, 32.0);
            let r = ui.interact(Rect::from_center_size(c, vec2(44.0, 44.0)), ui.id().with(name), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
            let p = ui.painter();
            p.line_segment([c, foot], Stroke::new(6.0, INK));
            p.circle_filled(c + vec2(3.0, 4.0), 21.0, INK);
            p.circle(c, if r.hovered() { 23.0 } else { 21.0 }, color, Stroke::new(3.0, INK));
            icon(p, c, 24.0, what, if matches!(what, Icon::Bang) { RED } else { INK });
            if r.on_hover_text(name).clicked() {
                go = Some(tab);
            }
        }
        if let Some(tab) = go {
            self.open_tab(tab);
        }
    }

    fn colors(&self, p: &egui::Painter, layer: Layer, plan: &Plan) {
        let v = &self.village.venture;
        let ground = plan.layout(self.site);
        let pen = Stroke::new(2.0, INK);
        match layer {
            Layer::Rent | Layer::Empty if v.opened.is_some() => {
                let w = &self.village.world;
                for shop in self.village.shops() {
                    let (b, f, x) = w.coords(shop);
                    let l = ground.shops[b];
                    let (n, unit) = (w.bays_of(shop) as f32, l.long / 8.0);
                    // The school's upper floor is shown on the back half of its roof.
                    let two = plan.letting_floors(b as u32) > 1;
                    let (deep, back) = if two { (l.deep / 2.0, l.deep * (0.25 - 0.5 * f as f32)) } else { (l.deep, 0.0) };
                    let part = Lot { at: l.point((x as f32 + n / 2.0) * unit - l.long / 2.0, back), long: n * unit, deep, ..l };
                    let color = if self.tab == Some(Tab::Improve) && self.shop == Some(shop) { LIME } else if layer == Layer::Rent { self.rent_color(shop) } else if w.business_at(shop).is_none() { RED } else { BAR };
                    self.flat(p, &part, self.foot(&l) + self.roof(plan, b), color, pen);
                }
            }
            Layer::Homes if v.opened.is_some() => {
                let mut left = v.homes_sold as u32;
                for r in &ground.rows {
                    let n = layout::in_row(r);
                    for h in 0..n {
                        let one = Lot { at: r.point((h as f32 + 0.5) * layout::HOME - r.long / 2.0, 0.0), long: layout::HOME, ..*r };
                        self.flat(p, &one, self.foot(r) + 9.6, if left > 0 { GREEN } else { YELLOW }, pen);
                        left = left.saturating_sub(1);
                    }
                }
            }
            Layer::Paths => {
                let shown = if self.preview { self.plan.layout(self.site) } else { ground };
                let roads = shown.roads.iter().map(|r| (&r.line, r.wide, Color32::from_rgb(0x2f, 0x6b, 0xff)));
                let walks = shown.walks.iter().map(|w| (w, layout::WALK, Color32::from_rgb(0xff, 0x8a, 0x1e)));
                for (line, wide, color) in roads.chain(walks) {
                    for w in line.windows(2) {
                        let n = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / 6.0).ceil().max(1.0) as usize;
                        let at = |k: usize| {
                            let t = k as f32 / n as f32;
                            let q = [w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])];
                            self.eye.project(kit::at(q, self.ground(q) + 0.3), self.screen)
                        };
                        for k in 0..n {
                            if let (Some((a, far)), Some((b, _))) = (at(k), at(k + 1)) {
                                let scale = 0.5 * self.screen.y / (FOV / 2.0).tan() / far;
                                p.line_segment([a, b], Stroke::new((0.8 * wide * scale).max(2.5), color));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // ---- the city ------------------------------------------------------------------------

    /// What the economy around the village is like, as far as the game knows it today.
    fn city_tab(&mut self, ui: &mut egui::Ui) {
        if ui.add(main("City map")).on_hover_text("Who lives and works where, how full the roads are, and which lots are empty, here and in other cities.").clicked() {
            self.town.open = !self.town.open;
        }
        ui.add_space(4.0);
        let v = &self.village.venture;
        let w = &self.village.world;
        let phase = w.cycle.phase;
        ui.label(match phase {
            Phase::Recession => "The country is in recession. Shops are harder to let, homes sell slowly, and banks lend less.",
            Phase::Recovery => "The worst is over, but it takes years until everything is back to normal.",
            Phase::Normal => "The economy is ordinary. Shops and homes find takers at their usual speed.",
            Phase::Boom => "Business is booming. Everything lets and sells fast, and interest is high.",
        });
        ui.add_space(4.0);
        title(ui, "Who is looking");
        let usual = self.site.townhomes.per_month;
        super::screens::meter(ui, v.home_pace() / (2.0 * usual), Color32::from_rgb(0xff, 0x5a, 0x4e), format!("{:.1} homes a month", v.home_pace()));
        let (all, let_) = self.village.nearby();
        super::screens::meter(ui, let_ as f64 / all.max(1) as f64, YELLOW, format!("{let_} of {all} units let nearby"));
        ui.add_space(4.0);
        title(ui, "Money");
        egui::Grid::new("city").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
            let mut row = |k: &str, value: String| {
                grey(ui, k);
                ui.label(value);
                ui.end_row();
            };
            row("A new home sells for", money(usd(v.home_price())));
            row("Building loans cost", format!("{:.1}% a year", 100.0 * v.building_rate()));
            row("Long-term loans cost", format!("{:.1}% a year", 100.0 * v.permanent_rate()));
        });
    }
}

/// The least of something along the edge of a lot.
fn near(l: &Lot, far: impl Fn(Point) -> f32) -> f32 {
    let c = l.corners();
    (0..4)
        .flat_map(|k| (0..40).map(move |i| (k, i as f32 / 40.0)))
        .map(|(k, t)| {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            far([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])
        })
        .fold(f32::MAX, f32::min)
}

fn fact(ui: &mut egui::Ui, name: &str, value: String, color: Color32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(5.0);
        ui.label(RichText::new(name).size(13.0).color(GREY));
        ui.label(RichText::new(value).font(FontId::new(20.0, head())).color(color));
    });
}
