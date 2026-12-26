//! The screens around the game: the title, the three steps of a new game, the settings and the
//! pause menu. White gaps, dark panels and painted scenes at full strength, unlike the map.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use bevy_egui::egui::emath::GuiRounding;
use bevy_egui::egui::{self, Align2, Color32, CornerRadius, FontId, Galley, Key, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, pos2, vec2};
use life_towers::city::CityData;
use life_towers::site::{Plan, Site, Stage, usd};
use life_towers::{live, sources};

use super::dock::head;
use super::screens::money;
use super::settings::Names;
use super::{Eye, Real};

const PANEL: Color32 = Color32::from_rgb(0x2a, 0x10, 0x40);
const RAISED: Color32 = Color32::from_rgb(0x43, 0x20, 0x5f);
const DARK: Color32 = Color32::from_rgb(0x1d, 0x08, 0x30);
const CREAM: Color32 = Color32::from_rgb(0xff, 0xe3, 0xc2);
const PINK: Color32 = Color32::from_rgb(0xff, 0x3f, 0x8e);
const ORANGE: Color32 = Color32::from_rgb(0xff, 0x8a, 0x3c);
const LINE: Color32 = Color32::from_rgb(0xff, 0xb3, 0x6b);
const FAINT: Color32 = Color32::from_rgb(0x6a, 0x4a, 0x86);
const SOFT: Color32 = Color32::from_rgb(0xd9, 0xc7, 0xea);
const BAD: Color32 = Color32::from_rgb(0xff, 0x9d, 0xb0);

/// The smallest sheet the screens are laid out on. It grows one way to fit the window.
const SHEET: egui::Vec2 = vec2(1440.0, 900.0);
const EDGE: f32 = 9.0;
const GAP: f32 = 8.0;
/// Where the panels under the heading begin.
const TOP: f32 = 97.0;
/// From the side of a panel to its text, where there is a lot of it.
const INSET: f32 = 26.0;
/// The most letters in a company name, and what it is called without one.
const NAME: usize = 28;
const OWNER: &str = "Your holding company";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Title,
    Place,
    Company,
    Plan,
    Saved,
    Settings,
    Sources,
    Paused,
}

impl Page {
    pub fn from_name(name: &str) -> Option<Page> {
        [Page::Title, Page::Place, Page::Company, Page::Plan, Page::Saved, Page::Settings, Page::Sources, Page::Paused].into_iter().find(|p| format!("{p:?}").eq_ignore_ascii_case(name))
    }
}

/// What one of the two plans promises before the game begins.
#[derive(Clone, Copy)]
struct Offer {
    plan: Plan,
    cost: life_towers::world::Money,
    chosen: f64,
    support: f64,
    lost: u32,
}

#[derive(Default)]
pub struct Menus {
    /// The screen that is open, if the game itself is not.
    pub page: Option<Page>,
    /// Where the settings and the sources go back to.
    from: Option<Page>,
    /// There is a game to go back to, and whether its clock ran.
    playing: bool,
    ran: bool,
    /// The list of made-up cities is shown instead of the real places.
    made_up: bool,
    /// Begin at the old school with more money, instead of on the empty lot next to it.
    big: bool,
    /// Play the last game's luck again.
    same_luck: bool,
    seed: u64,
    offers: Option<[Offer; 2]>,
    /// A button that has been pressed once and asks again.
    sure: Option<&'static str>,
    /// The saved game whose button to delete it has been pressed once.
    unwanted: Option<String>,
    /// Why a saved game could not be opened.
    failed: Option<String>,
    /// Every city that the game knows, and whom to thank for it.
    thanks: Option<Vec<[String; 2]>>,
    quit: bool,
    art: HashMap<&'static str, Option<TextureHandle>>,
}

impl Menus {
    pub fn at(page: Option<Page>) -> Menus {
        Menus { page, playing: !matches!(page, Some(Page::Title | Page::Place | Page::Company | Page::Plan | Page::Saved)), ..Default::default() }
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn stop_playing(&mut self) {
        self.playing = false;
    }

    pub fn wants_to_quit(&self) -> bool {
        self.quit
    }

    /// Pages before a new game begins. Only the old school needs a plan first.
    fn steps(&self) -> usize {
        if self.big { 3 } else { 2 }
    }

    /// A picture from assets/menus. Without it the panel stays dark.
    fn art(&mut self, ctx: &egui::Context, name: &'static str) -> Option<TextureHandle> {
        self.art
            .entry(name)
            .or_insert_with(|| {
                let picture = image::open(format!("assets/menus/{name}")).map_err(|e| eprintln!("assets/menus/{name}: {e}")).ok()?.into_rgba8();
                let size = [picture.width() as usize, picture.height() as usize];
                let picture = egui::ColorImage::from_rgba_unmultiplied(size, picture.as_raw());
                Some(ctx.load_texture(name, picture, egui::TextureOptions::LINEAR))
            })
            .clone()
    }
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq)]
enum Fill {
    /// The one that leads on.
    Hot,
    Plain(Color32),
    /// One of several, chosen or not.
    Pick(bool),
}

/// The window as a sheet of paper, measured in the units of [`SHEET`].
struct Sheet<'a> {
    ui: &'a mut egui::Ui,
    k: f32,
    /// Size of the sheet, and where it begins on the window.
    w: f32,
    h: f32,
    zero: Pos2,
}

impl<'a> Sheet<'a> {
    fn new(ui: &'a mut egui::Ui) -> Sheet<'a> {
        let all = ui.max_rect();
        let k = (all.width() / SHEET.x).min(all.height() / SHEET.y);
        Sheet { ui, k, w: all.width() / k, h: all.height() / k, zero: all.min }
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.zero + vec2(x, y) * self.k, vec2(w, h) * self.k)
    }

    fn fill(&self, x: f32, y: f32, w: f32, h: f32, color: Color32) {
        self.ui.painter().rect_filled(self.rect(x, y, w, h), 0.0, color);
    }

    fn body(&self, size: f32) -> FontId {
        FontId::proportional(size * self.k)
    }

    fn big(&self, size: f32) -> FontId {
        FontId::new(size * self.k, head())
    }

    fn text(&self, x: f32, y: f32, align: Align2, text: impl ToString, font: FontId, color: Color32) -> Rect {
        self.ui.painter().text(self.zero + vec2(x, y) * self.k, align, text, font, color)
    }

    /// Text that goes on over several lines, still to be drawn, and its height.
    fn lines(&self, w: f32, text: &str, font: FontId, color: Color32) -> (Arc<Galley>, f32) {
        let g = self.ui.painter().layout(text.to_owned(), font, color, w * self.k);
        let high = g.size().y / self.k;
        (g, high)
    }

    fn draw(&self, x: f32, y: f32, lines: Arc<Galley>) {
        self.ui.painter().galley(self.zero + vec2(x, y) * self.k, lines, Color32::WHITE);
    }

    fn wrapped(&self, x: f32, y: f32, w: f32, text: &str, font: FontId, color: Color32) {
        self.draw(x, y, self.lines(w, text, font, color).0);
    }

    /// Letters like the ones on the title: cream with a pink edge, and a little askew.
    fn heading(&self, x: f32, middle: f32, text: &str, size: f32) {
        let p = self.ui.painter();
        let g = p.layout_no_wrap(text.to_uppercase(), self.big(size), CREAM);
        let at = self.zero + vec2(x, middle) * self.k - vec2(0.0, 0.5 * g.size().y - 0.013 * g.size().x);
        let edge = 0.065 * size * self.k;
        for i in 0..20 {
            let a = i as f32 / 20.0 * std::f32::consts::TAU;
            p.add(egui::epaint::TextShape::new(at + edge * vec2(a.cos(), a.sin()), g.clone(), PINK).with_override_text_color(PINK).with_angle(-0.026));
        }
        p.add(egui::epaint::TextShape::new(at, g, CREAM).with_angle(-0.026));
    }

    /// From pink to orange.
    fn glow(&self, r: Rect) {
        let mut mesh = egui::Mesh::default();
        for (p, color) in [(r.left_top(), PINK), (r.right_top(), ORANGE), (r.right_bottom(), ORANGE), (r.left_bottom(), PINK)] {
            mesh.colored_vertex(p, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        self.ui.painter().add(Shape::mesh(mesh));
    }

    /// Something to press, with only its background drawn.
    fn press(&mut self, r: Rect, name: &str, fill: Fill) -> bool {
        let response = self.ui.interact(r, egui::Id::new(("menu", name)), Sense::click());
        let label = name.to_owned();
        response.widget_info(|| match fill {
            Fill::Pick(on) => egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, &label),
            _ => egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label),
        });
        let p = self.ui.painter();
        match fill {
            Fill::Hot => self.glow(r),
            Fill::Plain(color) => drop(p.rect_filled(r, 0.0, color)),
            Fill::Pick(on) => drop(p.rect_filled(r, 0.0, if on { CREAM } else { RAISED })),
        }
        if response.hovered() {
            p.rect_filled(r, 0.0, Color32::from_white_alpha(28));
        }
        if response.has_focus() {
            p.rect_stroke(r, 0.0, Stroke::new(4.0 * self.k, Color32::from_rgb(0xff, 0xd2, 0x3d)), egui::StrokeKind::Inside);
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn ink(fill: Fill) -> Color32 {
        if matches!(fill, Fill::Hot | Fill::Pick(true)) { DARK } else { Color32::WHITE }
    }

    /// A button with its name in the middle.
    fn button(&mut self, r: Rect, name: &str, size: f32, fill: Fill) -> bool {
        let hit = self.press(r, name, fill);
        self.ui.painter().text(r.center(), Align2::CENTER_CENTER, name.to_uppercase(), self.big(size), Self::ink(fill));
        hit
    }

    /// A button with its name on the left, and a line under it.
    fn wide(&mut self, r: Rect, name: &str, under: &str, size: f32, fill: Fill) -> bool {
        let hit = self.press(r, name, fill);
        let up = if under.is_empty() { 0.0 } else { 14.0 * self.k };
        let (p, x) = (self.ui.painter(), r.left() + 28.0 * self.k);
        p.text(pos2(x, r.center().y - up), Align2::LEFT_CENTER, name.to_uppercase(), self.big(size), Self::ink(fill));
        p.text(pos2(x, r.center().y + 0.42 * size * self.k + 4.0 * self.k), Align2::LEFT_CENTER, under, self.body(18.0), Self::ink(fill));
        hit
    }

    /// One of several answers: what it is, and what it means.
    fn answer(&mut self, r: Rect, name: &str, means: &str, on: bool) -> bool {
        let hit = self.press(r, name, Fill::Pick(on));
        let (p, x) = (self.ui.painter(), r.left() + 18.0 * self.k);
        p.text(pos2(x, r.center().y - 13.0 * self.k), Align2::LEFT_CENTER, name, self.body(21.0), Self::ink(Fill::Pick(on)));
        p.text(pos2(x, r.center().y + 14.0 * self.k), Align2::LEFT_CENTER, means, self.body(17.0), Self::ink(Fill::Pick(on)));
        hit
    }

    /// A picture that fills its place. What does not fit is cut off, least around `keep`.
    fn picture(&self, art: Option<TextureHandle>, r: Rect, keep: [f32; 2], zoom: f32) {
        self.ui.painter().rect_filled(r, 0.0, PANEL);
        let Some(t) = art else { return };
        let size = t.size_vec2();
        let k = (r.width() / size.x).max(r.height() / size.y) * zoom;
        let part = r.size() / (size * k);
        let from = vec2((1.0 - part.x) * keep[0], (1.0 - part.y) * keep[1]).to_pos2();
        self.ui.painter().image(t.id(), r, Rect::from_min_size(from, part), Color32::WHITE);
    }

    fn whole(&self, art: Option<TextureHandle>, r: Rect) {
        if let Some(t) = art {
            self.ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    /// The strip along the top, with the way back and how far along the player is.
    fn strip(&mut self, x: f32, title: &str, [step, of]: [usize; 2]) -> bool {
        let w = self.w - x - EDGE;
        self.fill(x, EDGE, w, 80.0, PANEL);
        let r = self.rect(x, EDGE, 80.0, 80.0);
        let back = self.press(r, "Back", Fill::Plain(RAISED));
        let (c, k) = (r.center(), self.k);
        self.ui.painter().add(Shape::line(vec![c + vec2(5.0, -10.0) * k, c + vec2(-5.0, 0.0) * k, c + vec2(5.0, 10.0) * k], Stroke::new(4.0 * k, Color32::WHITE)));
        self.heading(x + 112.0, EDGE + 40.0, title, 54.0);
        if step > 0 {
            let end = self.w - EDGE - 26.0;
            let long = 50.0 * of as f32;
            for i in 0..of {
                let r = self.rect(end + 6.0 - long + 50.0 * i as f32, EDGE + 33.0, 44.0, 14.0);
                if i < step {
                    self.glow(r);
                } else {
                    self.ui.painter().rect_filled(r, 0.0, FAINT);
                }
            }
            self.text(end - 8.0 - long, EDGE + 40.0, Align2::RIGHT_CENTER, format!("Step {step} of {of}"), self.body(18.0), Color32::WHITE);
        }
        back
    }

    /// A button that says less than its name, where several do the same to different things.
    fn named(&mut self, r: Rect, name: &str, text: &str, size: f32, fill: Fill) -> bool {
        let hit = self.press(r, name, fill);
        self.ui.painter().text(r.center(), Align2::CENTER_CENTER, text.to_uppercase(), self.big(size), Self::ink(fill));
        hit
    }

    /// Large letters on one line, smaller if they would be too long.
    fn fitting(&self, x: f32, y: f32, w: f32, text: &str, size: f32) {
        let wide = self.ui.painter().layout_no_wrap(text.to_owned(), self.big(size), Color32::WHITE).size().x / self.k;
        self.text(x, y, Align2::LEFT_CENTER, text, self.big(size * (w / wide).min(1.0)), Color32::WHITE);
    }

    /// A panel with the sources of one part of the world, each a way to its own page on the web. Returns its height,
    /// which is as much as the text needs if none is given.
    fn thanks(&mut self, x: f32, y: f32, w: f32, high: Option<f32>, part: &sources::Part) -> f32 {
        const ROW: f32 = 23.0;
        let mut at = 58.0;
        let lines: Vec<_> = part.from.iter().map(|source| {
            let (who, tall) = self.lines(w - 2.0 * INSET, &source.who, self.body(16.0), Color32::PLACEHOLDER);
            let top = at;
            at += ROW + tall + 11.0;
            (source, top, tall, who)
        }).collect();
        let high = high.unwrap_or(at + 8.0);
        self.fill(x, y, w, high, PANEL);
        self.text(x + INSET, y + 34.0, Align2::LEFT_CENTER, part.name.to_uppercase(), self.big(30.0), Color32::WHITE);
        for (source, top, tall, who) in lines {
            let r = self.rect(x + INSET, y + top, w - 2.0 * INSET, ROW + tall);
            let hit = self.ui.interact(r, egui::Id::new(("source", &part.name, &source.what)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, format!("{}: {}", source.what, source.who)));
            self.text(x + INSET, y + top + 0.5 * ROW, Align2::LEFT_CENTER, &source.what, self.body(18.0), Color32::WHITE);
            self.text(x + w - INSET, y + top + 0.5 * ROW, Align2::RIGHT_CENTER, &source.terms, self.body(15.0), LINE);
            let color = if hit.hovered() || hit.has_focus() { Color32::WHITE } else { SOFT };
            self.ui.painter().galley(r.min + vec2(0.0, ROW * self.k), who, color);
            if hit.clicked() {
                self.ui.ctx().open_url(egui::OpenUrl::new_tab(&source.link));
            }
        }
        high
    }

    fn row(&self, x: f32, y: f32, w: f32, name: &str, value: &str, color: Color32) {
        self.fill(x, y, w, 1.0, FAINT);
        self.text(x, y + 21.0, Align2::LEFT_CENTER, name, self.body(18.0), SOFT);
        self.text(x + w, y + 21.0, Align2::RIGHT_CENTER, value, self.body(18.0), color);
    }
}

fn fresh_luck() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.as_millis() as u64) & 0x7fff_ffff
}

fn offers(site: &'static Site, seed: u64) -> [Offer; 2] {
    [false, true].map(|keep_school| {
        let plan = Plan { keep_school, ..Plan::default() }.sensible(site);
        let mut v = life_towers::site::Venture::new(site, seed);
        v.revise(plan).expect("a new project can have any plan");
        Offer { plan, cost: v.outlook(plan).cost, chosen: v.selection_odds(), support: v.support, lost: v.slump_odds(plan).lost }
    })
}

impl Real {
    /// Stop the clock and open the pause menu.
    pub fn pause(&mut self) {
        self.menus.ran = std::mem::take(&mut self.running);
        self.go_to(Page::Paused);
    }

    pub fn go_to(&mut self, page: Page) {
        if matches!(page, Page::Settings | Page::Sources) {
            self.menus.from = self.menus.page;
        }
        if matches!(page, Page::Paused | Page::Title | Page::Saved) {
            self.save_now();
            self.saves.first = 0;
        }
        (self.menus.sure, self.menus.unwanted, self.menus.failed, self.menus.thanks) = (None, None, None, None);
        self.menus.page = Some(page);
    }

    fn back_to_the_game(&mut self) {
        self.menus.page = None;
        self.running = std::mem::take(&mut self.menus.ran) && !self.over();
    }

    /// Begin again with this luck: at the old school with this plan, or small on the empty lot next to it.
    pub fn begin(&mut self, seed: u64, plan: Option<Plan>) {
        self.save_now();
        self.start_from(Real::new(super::Options { seed: Some(seed), small: plan.is_none(), plan, ..Default::default() }));
        self.saves.new_game();
        (self.eye, self.goal) = (Eye::over(self.site), Eye::over(self.site));
    }

    /// Put another game in the place of this one. The window, the settings and the pictures stay.
    pub fn start_from(&mut self, new: Real) {
        let mut old = std::mem::replace(self, new);
        self.land = old.home.clone();
        self.home = old.home;
        self.places = old.places;
        (self.screen, self.dressed, self.art, self.shot) = (old.screen, old.dressed, old.art, old.shot);
        old.settings.last_seed = Some(self.seed);
        old.settings.save();
        self.settings = old.settings;
        self.saves = old.saves;
        self.menus = Menus { playing: true, art: old.menus.art, ..Default::default() };
    }

    /// Ask again if the game in progress would be lost, because it could not be saved. True once it is sure.
    fn certain(&mut self, name: &'static str) -> bool {
        if !self.menus.playing || self.save_now() || self.menus.sure == Some(name) {
            return true;
        }
        self.menus.sure = Some(name);
        false
    }

    /// The open screen. Returns false when there is none.
    pub fn draw_menus(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(page) = self.menus.page else { return false };
        self.running = false;
        let mut s = Sheet::new(ui);
        if page != Page::Paused {
            s.fill(0.0, 0.0, s.w, s.h, Color32::WHITE);
        }
        let back = match page {
            Page::Title => self.title_page(&mut s),
            Page::Place => self.place_page(&mut s),
            Page::Company => self.company_page(&mut s),
            Page::Plan => self.plan_page(&mut s),
            Page::Saved => self.saved_page(&mut s),
            Page::Settings => self.settings_page(&mut s),
            Page::Sources => self.sources_page(&mut s),
            Page::Paused => self.pause_page(&mut s),
        };
        let typing = ui.ctx().memory(|m| m.focused().is_some_and(|f| f == name_box()));
        if self.menus.page == Some(page) && (back || !typing && ui.input(|i| i.key_pressed(Key::Escape))) {
            match page {
                Page::Title => {}
                Page::Place | Page::Saved => self.go_to(Page::Title),
                Page::Company => self.go_to(Page::Place),
                Page::Plan => self.go_to(Page::Company),
                Page::Settings | Page::Sources => {
                    let from = self.menus.from.unwrap_or(Page::Title);
                    self.go_to(from);
                }
                Page::Paused => self.back_to_the_game(),
            }
        }
        if self.menus.page != Some(page) {
            // Whatever was being typed in belongs to the last screen.
            ui.ctx().memory_mut(|m| m.stop_text_input());
            ui.ctx().request_repaint();
        }
        true
    }

    fn title_page(&mut self, s: &mut Sheet) -> bool {
        let ctx = s.ui.ctx().clone();
        let (high, low) = (s.h - 119.0 - GAP - EDGE, s.h - 119.0);
        // One tall picture on the left, one over two on the right.
        let left = 0.4 * (s.w - 2.0 * EDGE);
        let (x, w) = (EDGE + left + GAP, s.w - 2.0 * EDGE - left - GAP);
        let (upper, half) = (0.495 * (high - GAP), 0.5 * (w - GAP));
        let tall = s.rect(EDGE, EDGE, left, high);
        s.picture(self.menus.art(&ctx, "site.jpg"), tall, [0.36, 0.3], 1.16);
        s.picture(self.menus.art(&ctx, "shops.jpg"), s.rect(x, EDGE, w, upper), [0.5, 0.62], 1.0);
        let y = EDGE + upper + GAP;
        s.picture(self.menus.art(&ctx, "homes.jpg"), s.rect(x, y, half, high - upper - GAP), [0.22, 0.5], 1.0);
        s.picture(self.menus.art(&ctx, "river.jpg"), s.rect(x + half + GAP, y, half, high - upper - GAP), [0.42, 0.5], 1.0);
        let tall_builder = 0.835 * high;
        let wide = tall_builder * 500.0 / 710.0;
        s.whole(self.menus.art(&ctx, "builder.png"), s.rect(EDGE + 0.52 * left - 0.5 * wide, EDGE + high - tall_builder, wide, tall_builder));
        s.whole(self.menus.art(&ctx, "logo.png"), s.rect(x - 180.0, y - 146.0, 720.0, 297.0));

        let playing = self.menus.playing;
        let latest = if playing { None } else { self.saves.latest() };
        let any = !self.saves.list().is_empty();
        let names: Vec<&'static str> = [("Continue", playing || latest.is_some()), ("New game", true), ("Saved games", any), ("Settings", true), ("Quit", true)].into_iter().filter(|n| n.1).map(|n| n.0).collect();
        let one = (s.w - 2.0 * EDGE - GAP * (names.len() - 1) as f32) / (names.len() as f32 + 1.0);
        let mut at = EDGE;
        for (i, &name) in names.iter().enumerate() {
            let w = if i == 0 { 2.0 * one } else { one };
            let mut r = s.rect(at, low, w, 110.0);
            if name == "Settings" {
                // The sources share its place.
                r = s.rect(at, low, w, 0.5 * (110.0 - GAP));
                if s.wide(s.rect(at, low + 0.5 * (110.0 + GAP), w, 0.5 * (110.0 - GAP)), "Sources", "", 28.0, Fill::Plain(PANEL)) {
                    self.go_to(Page::Sources);
                }
            }
            at += w + GAP;
            let asked = self.menus.sure == Some(name);
            let under = match name {
                "Continue" => match &latest {
                    Some((_, card)) => format!("{}, {}", card.place, card.date),
                    None => format!("{}, {}", self.site.name, self.village.venture.date()),
                },
                "New game" if i == 0 => "Buy land, build, and find tenants".to_owned(),
                "Quit" if asked => "Press again. Your game is lost".to_owned(),
                "Quit" if self.unsafe_game() => "Your game is not saved".to_owned(),
                _ => String::new(),
            };
            let size = match name {
                _ if i == 0 => 50.0,
                "Settings" => 28.0,
                _ => 34.0,
            };
            if s.wide(r, name, &under, size, if i == 0 { Fill::Hot } else { Fill::Plain(PANEL) }) {
                match name {
                    "Continue" => match &latest {
                        Some((id, _)) => self.go_on_with(&id.clone()),
                        None => self.back_to_the_game(),
                    },
                    "Saved games" => self.go_to(Page::Saved),
                    "New game" => self.go_to(Page::Place),
                    "Settings" => self.go_to(Page::Settings),
                    _ => self.menus.quit = self.certain(name),
                }
            }
        }
        false
    }

    /// Would the game in progress be lost if it ended now?
    fn unsafe_game(&self) -> bool {
        self.menus.playing && !self.saves.safe()
    }

    /// What starting something else does to the game in progress.
    fn warning(&self) -> Option<String> {
        self.unsafe_game().then(|| format!("This ends your game in {}, which is not saved.", self.site.name))
    }

    /// Open a saved game, or say on the list of them why that does not work.
    fn go_on_with(&mut self, id: &str) {
        if self.menus.playing && self.saves.is_current(id) {
            self.back_to_the_game();
        } else if self.certain("open")
            && let Err(e) = self.open_game(id)
        {
            if self.menus.page != Some(Page::Saved) {
                self.go_to(Page::Saved);
            }
            self.menus.failed = Some(e);
        }
    }

    /// Every saved game, three at a time.
    fn saved_page(&mut self, s: &mut Sheet) -> bool {
        const EACH: usize = 3;
        let ctx = s.ui.ctx().clone();
        let back = s.strip(EDGE, "Saved games", [0, 0]);
        let count = self.saves.list().len();
        self.saves.first = self.saves.first.min(count.saturating_sub(1) / EACH * EACH);
        let first = self.saves.first;
        let games: Vec<_> = self.saves.list().iter().skip(first).take(EACH).map(|e| (e.id.clone(), e.card.clone())).collect();
        let w = (s.w - 2.0 * EDGE - GAP * (EACH - 1) as f32) / EACH as f32;
        let end = s.h - EDGE;
        let (line, keys) = (78.0, 72.0);
        let foot = end - line - GAP - keys;
        let high = foot - GAP - TOP;
        let picture = 0.45 * high;
        let (mut open, mut delete) = (None, None);
        for i in 0..EACH {
            let x = EDGE + i as f32 * (w + GAP);
            s.fill(x, TOP, w, high, PANEL);
            let Some((id, card)) = games.get(i) else {
                s.fill(x, foot, w, keys, PANEL);
                continue;
            };
            let number = first + i + 1;
            let (tx, tw) = (x + 26.0, w - 52.0);
            let y = TOP + picture;
            let asked = self.menus.unwanted.as_deref() == Some(id);
            let side = if card.is_ok() { 0.27 * w } else { w };
            let r = s.rect(x + w - side, foot, side, keys);
            if s.named(r, &format!("Delete {number}"), if asked { "Sure?" } else { "Delete" }, 26.0, Fill::Plain(PANEL)) {
                delete = Some(id.clone());
            }
            match card {
                Ok(c) => {
                    let (art, keep, zoom) = match (c.building, c.open, c.homes) {
                        (true, _, _) => ("building.jpg", [0.5, 0.5], 1.0),
                        (_, true, true) => ("homes.jpg", [0.22, 0.5], 1.0),
                        (_, true, false) => ("shops.jpg", [0.5, 0.62], 1.0),
                        _ => ("school.jpg", [0.0, 0.36], 1.2),
                    };
                    s.picture(self.menus.art(&ctx, art), s.rect(x, TOP, w, picture), keep, zoom);
                    s.fitting(tx, y + 38.0, tw, &c.place.to_uppercase(), 36.0);
                    let more = match c.projects {
                        0 | 1 => String::new(),
                        2 => ", and 1 other project".to_owned(),
                        n => format!(", and {} other projects", n - 1),
                    };
                    s.text(tx, y + 72.0, Align2::LEFT_CENTER, format!("{}{more}", c.date), s.body(18.0), SOFT);
                    let company = if c.company.is_empty() { OWNER } else { &c.company };
                    for (k, (name, value)) in [("Company", company), ("Stage", &c.stage), ("Your cash", &money(c.cash)), ("Economy", &c.economy), ("Bank", &c.bank)].into_iter().enumerate() {
                        s.row(tx, y + 96.0 + 42.0 * k as f32, tw, name, value, if name == "Bank" && c.trouble { BAD } else { Color32::WHITE });
                    }
                    let r = s.rect(x, foot, w - side - GAP, keys);
                    if s.named(r, &format!("Continue {number}"), "Continue", 32.0, if number == 1 { Fill::Hot } else { Fill::Plain(RAISED) }) {
                        open = Some(id.clone());
                    }
                }
                Err(e) => {
                    s.text(tx, y + 38.0, Align2::LEFT_CENTER, "CANNOT BE OPENED", s.big(36.0), Color32::WHITE);
                    s.wrapped(tx, y + 62.0, tw, e, s.body(18.0), BAD);
                }
            }
        }
        s.fill(EDGE, end - line, s.w - 2.0 * EDGE, line, PANEL);
        let (text, color) = match (&self.menus.failed, &self.menus.unwanted) {
            (Some(e), _) => (e.as_str(), BAD),
            (_, Some(_)) => ("Press again to delete this game for good.", BAD),
            _ if self.menus.sure.is_some() => ("Press again. Your game in progress is not saved.", BAD),
            _ if count == 0 => ("There are no saved games yet.", Color32::WHITE),
            _ => ("The game saves itself while you play, and when you stop.", Color32::WHITE),
        };
        let room = s.w - 2.0 * EDGE - 60.0 - if count > EACH { 480.0 } else { 0.0 };
        let (told, tall) = s.lines(room, text, s.body(20.0), color);
        s.draw(EDGE + 30.0, end - (line + tall) / 2.0, told);
        if count > EACH {
            let last = s.w - EDGE;
            for (name, x, to) in [("Newer", last - 330.0, first.checked_sub(EACH)), ("Older", last - 161.0, Some(first + EACH).filter(|&n| n < count))] {
                let Some(to) = to else { continue };
                if s.button(s.rect(x, end - line, 161.0, line), name, 26.0, Fill::Plain(RAISED)) {
                    self.saves.first = to;
                    self.menus.unwanted = None;
                }
            }
            s.text(last - 350.0, end - line / 2.0, Align2::RIGHT_CENTER, format!("{} to {} of {count}", first + 1, first + games.len()), s.body(18.0), SOFT);
        }
        if let Some(id) = delete {
            (self.menus.failed, self.menus.sure) = (None, None);
            if self.menus.unwanted.as_ref() == Some(&id) {
                self.menus.unwanted = None;
                self.delete_game(&id);
            } else {
                self.menus.unwanted = Some(id);
            }
        }
        if let Some(id) = open {
            (self.menus.failed, self.menus.unwanted) = (None, None);
            self.go_on_with(&id);
        }
        back
    }

    fn place_page(&mut self, s: &mut Sheet) -> bool {
        let ctx = s.ui.ctx().clone();
        let back = s.strip(EDGE, "Where do you want to build?", [1, self.menus.steps()]);
        let high = s.h - TOP - EDGE;
        let side = 456.0;
        let w = s.w - 2.0 * EDGE - side - GAP;
        let r = s.rect(EDGE, TOP, w, high);
        let mut sea = egui::Mesh::default();
        let (bright, deep) = (Color32::from_rgb(0xe8, 0x5d, 0xa4), Color32::from_rgb(0x4a, 0x1c, 0x78));
        for (p, color) in [(r.left_top(), bright), (r.right_top(), bright), (r.right_bottom(), deep), (r.left_bottom(), deep)] {
            sea.colored_vertex(p, color);
        }
        sea.add_triangle(0, 1, 2);
        sea.add_triangle(0, 2, 3);
        s.ui.painter().add(Shape::mesh(sea));
        let wide = w.min((high - 90.0) * 1300.0 / 860.0);
        let (mx, my, tall) = (EDGE + 0.5 * (w - wide), TOP + 0.45 * (high - wide * 860.0 / 1300.0), wide * 860.0 / 1300.0);
        s.whole(self.menus.art(&ctx, "america.png"), s.rect(mx, my, wide, tall));
        if !self.menus.made_up {
            // Where the site is on the picture.
            let (px, py) = (mx + 0.8287 * wide, my + 0.4992 * tall);
            s.ui.painter().circle(s.rect(px, py, 0.0, 0.0).min, 11.0 * s.k, Color32::WHITE, Stroke::new(5.0 * s.k, DARK));
            s.glow(s.rect(px - 190.0, py + 28.0, 222.0, 78.0));
            s.text(px - 174.0, py + 53.0, Align2::LEFT_CENTER, "DEEP CREEK", s.big(30.0), DARK);
            s.text(px - 174.0, py + 82.0, Align2::LEFT_CENTER, "Chesapeake, Virginia", s.body(18.0), DARK);
        }
        let low = s.h - EDGE;
        s.text(EDGE + 24.0, low - 50.0, Align2::LEFT_CENTER, "Once you begin, the city map leads to any town in the world.", s.body(19.0), Color32::WHITE);
        let tour = s.rect(EDGE + w - 344.0, low - 76.0, 320.0, 52.0);
        if s.button(tour, "Look around New Lynn, Auckland", 21.0, Fill::Plain(PANEL)) && self.certain("tour") {
            self.leave = Some(vec!["--map".into(), "auckland-new-lynn".into()]);
        }
        if self.menus.sure == Some("tour") {
            s.text(EDGE + w - 24.0, low - 92.0, Align2::RIGHT_CENTER, "Press again. Your game is not saved.", s.body(17.0), Color32::WHITE);
        }

        let x = s.w - EDGE - side;
        s.fill(x, TOP, side, high, PANEL);
        for (i, name) in ["Real places", "Made-up cities"].into_iter().enumerate() {
            let r = s.rect(x + i as f32 * side / 2.0, TOP, side / 2.0, 62.0);
            if s.button(r, name, 25.0, Fill::Pick(self.menus.made_up == (i == 1))) {
                self.menus.made_up = i == 1;
                self.menus.sure = None;
            }
        }
        let (tx, tw) = (x + 28.0, side - 56.0);
        let go = s.rect(x, low - 84.0, side, 84.0);
        if self.menus.made_up {
            s.text(tx, TOP + 104.0, Align2::LEFT_CENTER, "OFFICE TOWERS", s.big(36.0), Color32::WHITE);
            s.wrapped(tx, TOP + 128.0, tw, "Start small. Bigger places open up as you get richer.", s.body(18.0), SOFT);
            // The same ladder as in the career.
            let kinds = life_towers::career::kinds();
            for (i, kind) in kinds.iter().enumerate() {
                let y = TOP + 196.0 + 78.0 * i as f32;
                s.fill(tx, y, tw, 1.0, FAINT);
                s.text(tx, y + 26.0, Align2::LEFT_CENTER, &kind.name, s.body(21.0), Color32::WHITE);
                let towers = if kind.towers == 1 { "1 building".to_owned() } else { format!("{} buildings", kind.towers) };
                s.text(tx, y + 53.0, Align2::LEFT_CENTER, towers, s.body(17.0), SOFT);
                let when = if i == 0 { "Start here".to_owned() } else { format!("When worth {}", worth(kinds[i - 1].goal)) };
                s.text(tx + tw, y + 39.0, Align2::RIGHT_CENTER, when, s.body(18.0), if i == 0 { LINE } else { Color32::WHITE });
            }
            if s.button(go, "Start in a small town", 36.0, Fill::Hot) && self.certain("towers") {
                self.leave = Some(vec!["--start".into(), "1".into()]);
            }
            if self.menus.sure == Some("towers") {
                s.wrapped(tx, low - 140.0, tw, "Press again. Your game is not saved.", s.body(18.0), BAD);
            }
            return back;
        }
        let site = Site::deep_creek();
        let picture = (0.34 * high).max(230.0);
        s.picture(self.menus.art(&ctx, "school.jpg"), s.rect(x, TOP + 62.0, side, picture), [0.0, 0.36], 1.45);
        let y = TOP + 62.0 + picture;
        s.text(tx, y + 40.0, Align2::LEFT_CENTER, "THE OLD DEEP CREEK SCHOOL", s.big(35.0), Color32::WHITE);
        s.text(tx, y + 72.0, Align2::LEFT_CENTER, "Closed in 2013. The city wants a village center.", s.body(17.5), SOFT);
        let begins = life_towers::site::Venture::new(site, 1).date().to_string();
        for (i, (name, value)) in [
            ("Land", format!("{:.2} acres", site.land.acres)),
            ("Land price", format!("{} (our guess)", money(usd(site.land.price)))),
            ("You start with", format!("{} or {}", cash(Site::corner_lot()), cash(site))),
            ("First day", begins),
        ].iter().enumerate() {
            s.row(tx, y + 98.0 + 42.0 * i as f32, tw, name, value, Color32::WHITE);
        }
        if let Some(text) = self.warning() {
            s.wrapped(tx, low - 142.0, tw, &text, s.body(17.0), BAD);
        }
        if s.button(go, "Build here", 38.0, Fill::Hot) {
            self.go_to(Page::Company);
        }
        back
    }

    fn company_page(&mut self, s: &mut Sheet) -> bool {
        let ctx = s.ui.ctx().clone();
        let back = s.strip(EDGE, "Set up your company", [2, self.menus.steps()]);
        let high = s.h - TOP - EDGE;
        s.picture(self.menus.art(&ctx, "you.jpg"), s.rect(EDGE, TOP, 430.0, high), [0.5, 1.0], 1.0);
        let x = EDGE + 430.0 + GAP;
        let w = s.w - x - EDGE;
        let upper = 0.495 * (high - GAP);
        s.fill(x, TOP, w, upper, PANEL);
        let row = 76.0;
        let gap = (upper - 60.0 - 3.0 * row) / 5.0;
        let (ax, aw) = (x + 220.0, w - 252.0);

        let y = TOP + gap;
        s.text(x + 32.0, y + 30.0, Align2::LEFT_CENTER, "Company name", s.body(21.0), Color32::WHITE);
        let r = s.rect(ax, y, aw, 60.0);
        s.ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::WHITE);
        let font = s.body(24.0);
        let edit = egui::TextEdit::singleline(&mut self.settings.company).id(name_box()).char_limit(NAME).font(font).text_color(DARK).frame(egui::Frame::NONE).vertical_align(egui::Align::Center).hint_text(egui::RichText::new(OWNER).color(FAINT)).desired_width(f32::INFINITY);
        let typed = s.ui.put(r.shrink2(vec2(18.0 * s.k, 0.0)), edit);
        typed.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Company name"));

        let half = (aw - GAP) / 2.0;
        let mut y = y + 60.0 + gap;
        s.text(x + 32.0, y + row / 2.0, Align2::LEFT_CENTER, "How you start", s.body(21.0), Color32::WHITE);
        let starts = [
            ("Small: the empty lot", format!("{}. Work up to the school", cash(Site::corner_lot())), false),
            ("Big: the old school", format!("{}. Build a whole village", cash(Site::deep_creek())), true),
        ];
        for (i, (name, means, big)) in starts.into_iter().enumerate() {
            if s.answer(s.rect(ax + i as f32 * (half + GAP), y, half, row), name, &means, self.menus.big == big) {
                self.menus.big = big;
                self.menus.sure = None;
            }
        }
        y += row + gap;
        s.text(x + 32.0, y + row / 2.0, Align2::LEFT_CENTER, "The economy", s.body(21.0), Color32::WHITE);
        if s.answer(s.rect(ax, y, half, row), "Surprise me", "New booms and slumps", !self.menus.same_luck) {
            self.menus.same_luck = false;
        }
        let last = self.settings.last_seed;
        if s.answer(s.rect(ax + half + GAP, y, half, row), "Play my last game again", if last.is_some() { "The same luck as before" } else { "You have not played yet" }, self.menus.same_luck) {
            self.menus.same_luck = last.is_some();
        }
        y += row + gap;
        s.text(x + 32.0, y + row / 2.0, Align2::LEFT_CENTER, "Help on the way", s.body(21.0), Color32::WHITE);
        for (i, (name, means, notes)) in [("Explain as I go", "A short note at each step", true), ("Just the numbers", "You know how loans work", false)].into_iter().enumerate() {
            if s.answer(s.rect(ax + i as f32 * (half + GAP), y, half, row), name, means, self.settings.notes == notes) {
                self.settings.notes = notes;
            }
        }

        // Which company owns which.
        let (y0, low) = (TOP + upper + GAP, high - upper - GAP);
        s.fill(x, y0, w, low, PANEL);
        s.text(x + 32.0, y0 + 48.0, Align2::LEFT_CENTER, "WHAT YOU WILL OWN", s.big(34.0), Color32::WHITE);
        let third = (w - 48.0 - 2.0 * 12.0) / 3.0;
        let site = if self.menus.big { Site::deep_creek() } else { Site::corner_lot() };
        let (ty, by) = (y0 + 26.0, y0 + 180.0);
        let middle = |i: usize| x + 24.0 + i as f32 * (third + 12.0) + third / 2.0;
        s.fill(middle(1) - 2.0, ty + 92.0, 4.0, 34.0, LINE);
        s.fill(middle(0) - 2.0, ty + 124.0, middle(2) - middle(0) + 4.0, 4.0, LINE);
        let own = |s: &Sheet, cx: f32, y: f32, name: &str, does: &str, color: Color32, ink: Color32| {
            s.fill(cx - third / 2.0, y, third, 92.0, color);
            s.text(cx - third / 2.0 + 16.0, y + 32.0, Align2::LEFT_CENTER, name, s.body(20.0), ink);
            s.text(cx - third / 2.0 + 16.0, y + 60.0, Align2::LEFT_CENTER, does, s.body(17.0), ink);
        };
        own(s, middle(1), ty, self.company(), &format!("Holds your {}", money(usd(site.player.cash))), CREAM, DARK);
        for (i, (name, does)) in [("Development company", "Earns fees while building"), ("Management company", "Earns a share of the rent"), (&*format!("{} LLC", site.name), "Owns the land, owes the bank")].into_iter().enumerate() {
            s.fill(middle(i) - 2.0, ty + 124.0, 4.0, 30.0, LINE);
            own(s, middle(i), by, name, does, if i == 2 { PINK } else { RAISED }, if i == 2 { DARK } else { Color32::WHITE });
        }
        let end = s.h - EDGE;
        // There is nothing to decide about the small lot before the game begins.
        let ends = self.warning().filter(|_| !self.menus.big);
        let (text, color) = ends.as_deref().map_or(("If the project fails, the bank can only take the pink one.", Color32::WHITE), |t| (t, BAD));
        s.text(x + 32.0, end - 46.0, Align2::LEFT_CENTER, text, s.body(20.0), color);
        if s.button(s.rect(x + w - 328.0, end - 92.0, 328.0, 92.0), if self.menus.big { "Next: the plan" } else { "Start small" }, 38.0, Fill::Hot) {
            self.settings.save();
            self.menus.seed = last.filter(|_| self.menus.same_luck).unwrap_or_else(fresh_luck);
            if self.menus.big {
                self.menus.offers = None;
                self.go_to(Page::Plan);
            } else {
                self.begin(self.menus.seed, None);
                return false;
            }
        }
        back
    }

    fn plan_page(&mut self, s: &mut Sheet) -> bool {
        let ctx = s.ui.ctx().clone();
        let back = s.strip(EDGE, "What happens to the school?", [3, 3]);
        let seed = self.menus.seed;
        let offers = *self.menus.offers.get_or_insert_with(|| offers(Site::deep_creek(), seed));
        let high = s.h - TOP - EDGE;
        let w = (s.w - 2.0 * EDGE - GAP) / 2.0;
        let picture = 0.54 * high;
        let low = s.h - EDGE;
        let words = [
            ("building.jpg", "Clear it and build new", "New buildings with shops, flats and a plaza, and rows of homes.", "Start with a clear site", [0.5, 0.5], 1.0),
            ("school.jpg", "Keep the old school", "It becomes a market hall. Tax credits help pay.", "Start with the old school", [0.0, 0.34], 1.32),
        ];
        for (i, ((art, name, means, go, keep, zoom), offer)) in words.into_iter().zip(offers).enumerate() {
            let x = EDGE + i as f32 * (w + GAP);
            s.fill(x, TOP, w, high, PANEL);
            s.picture(self.menus.art(&ctx, art), s.rect(x, TOP, w, picture), keep, zoom);
            let y = TOP + picture;
            s.text(x + 32.0, y + 48.0, Align2::LEFT_CENTER, name.to_uppercase(), s.big(46.0), Color32::WHITE);
            s.text(x + 32.0, y + 90.0, Align2::LEFT_CENTER, means, s.body(19.0), SOFT);
            let figures = [
                (money(offer.cost), "to build", CREAM),
                (format!("{:.0}%", 100.0 * offer.chosen), "city picks it", CREAM),
                (format!("{:.0}", offer.support), "local support", CREAM),
                (format!("{} in 100", offer.lost), "lost in a slump", BAD),
            ];
            for (n, (figure, of, color)) in figures.into_iter().enumerate() {
                let fx = x + 32.0 + n as f32 * (w - 48.0) / 4.0;
                s.text(fx, y + 146.0, Align2::LEFT_CENTER, figure, s.big(44.0), color);
                s.text(fx, y + 180.0, Align2::LEFT_CENTER, of, s.body(18.0), Color32::WHITE);
            }
            if let Some(text) = self.warning() {
                s.text(x + 32.0, low - 116.0, Align2::LEFT_CENTER, text, s.body(18.0), BAD);
            }
            if s.button(s.rect(x, low - 92.0, w, 92.0), go, 38.0, Fill::Hot) {
                self.begin(seed, Some(offer.plan));
                return false;
            }
        }
        back
    }

    fn settings_page(&mut self, s: &mut Sheet) -> bool {
        let ctx = s.ui.ctx().clone();
        s.picture(self.menus.art(&ctx, "homes.jpg"), s.rect(EDGE, EDGE, 480.0, s.h - 2.0 * EDGE), [0.18, 0.5], 1.0);
        let x = EDGE + 480.0 + GAP;
        let back = s.strip(x, "Settings", [0, 0]);
        let w = s.w - x - EDGE;
        let high = (s.h - TOP - EDGE - 5.0 * GAP) / 6.0;
        let was = self.settings.clone();
        let set = &mut self.settings;
        let mut y = TOP;
        let mut line = |name: &str, picks: &[(&str, bool)]| -> Option<usize> {
            s.fill(x, y, w, high, PANEL);
            s.text(x + 32.0, y + high / 2.0, Align2::LEFT_CENTER, name.to_uppercase(), s.big(34.0), Color32::WHITE);
            let font = s.body(20.0);
            let wide: Vec<f32> = picks.iter().map(|p| s.ui.painter().layout_no_wrap(p.0.to_owned(), font.clone(), DARK).size().x / s.k + 48.0).collect();
            let mut at = x + w - 32.0 - wide.iter().sum::<f32>() - 4.0 * (picks.len() - 1) as f32;
            let mut hit = None;
            for (i, (&(pick, on), wide)) in picks.iter().zip(wide).enumerate() {
                let r = s.rect(at, y + high / 2.0 - 30.0, wide, 60.0);
                at += wide + 4.0;
                if s.press(r, &format!("{name}: {pick}"), Fill::Pick(on)) {
                    hit = Some(i);
                }
                s.ui.painter().text(r.center(), Align2::CENTER_CENTER, pick, font.clone(), Sheet::ink(Fill::Pick(on)));
            }
            y += high + GAP;
            hit
        };
        const SIZES: [u32; 3] = [0, 15, 30];
        if let Some(i) = line("Text in the game", &[("Normal", set.text == SIZES[0]), ("Large", set.text == SIZES[1]), ("Largest", set.text == SIZES[2])]) {
            set.text = SIZES[i];
        }
        if let Some(i) = line("Camera", &[("Glide", !set.jump), ("Jump", set.jump)]) {
            set.jump = i == 1;
        }
        const NAMES: [Names; 3] = [Names::Always, Names::Pointed, Names::Never];
        if let Some(i) = line("Names on the map", &[("Always", set.names == NAMES[0]), ("When I point", set.names == NAMES[1]), ("Never", set.names == NAMES[2])]) {
            set.names = NAMES[i];
        }
        if let Some(i) = line("Stop the clock", &[("For decisions", !set.all_news), ("For all news", set.all_news)]) {
            set.all_news = i == 1;
        }
        if let Some(i) = line("Notes that explain", &[("On", set.notes), ("Off", !set.notes)]) {
            set.notes = i == 0;
        }
        if let Some(i) = line("Window", &[("Full screen", set.full_screen), ("In a window", !set.full_screen)]) {
            set.full_screen = i == 0;
        }
        if self.settings != was {
            self.settings.save();
        }
        back
    }

    /// Whom to thank for the maps and figures. The maps do not name them, so everybody has to be here.
    fn sources_page(&mut self, s: &mut Sheet) -> bool {
        let back = s.strip(EDGE, "Sources", [0, 0]);
        let w = (s.w - 2.0 * EDGE - 2.0 * GAP) / 3.0;
        let (line, end) = (78.0, s.h - EDGE);
        let foot = end - line;
        // Two parts below each other, and what is left of the height goes to the second.
        for (i, two) in sources::all().chunks(2).enumerate() {
            let (x, mut y) = (EDGE + i as f32 * (w + GAP), TOP);
            for (n, part) in two.iter().enumerate() {
                y += s.thanks(x, y, w, (n + 1 == two.len()).then_some(foot - GAP - y), part) + GAP;
            }
        }
        let x = EDGE + 2.0 * (w + GAP);
        s.fill(x, TOP, w, foot - GAP - TOP, PANEL);
        s.text(x + INSET, TOP + 34.0, Align2::LEFT_CENTER, "CITY BY CITY", s.big(30.0), Color32::WHITE);
        // The player can find any number of cities, so this list can be long.
        let cities = self.menus.thanks.get_or_insert_with(city_sources);
        let (r, k) = (s.rect(x + INSET, TOP + 58.0, w - INSET - 10.0, foot - GAP - TOP - 70.0).round_ui(), s.k);
        let (names, small) = (s.body(18.0), s.body(16.0));
        s.ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            // Where the list goes on, it fades into the color of this frame.
            egui::Frame::new().fill(PANEL).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    for [name, who] in cities.iter() {
                        ui.label(egui::RichText::new(name).font(names.clone()).color(Color32::WHITE));
                        ui.label(egui::RichText::new(who).font(small.clone()).color(SOFT));
                        ui.add_space(11.0 * k);
                    }
                });
            });
        });
        s.fill(EDGE, foot, s.w - 2.0 * EDGE, line, PANEL);
        s.text(EDGE + INSET, foot + 26.0, Align2::LEFT_CENTER, "Click a source to read more. Everything was changed to fit the game. CC BY 4.0 is short for creativecommons.org/licenses/by/4.0", s.body(17.0), Color32::WHITE);
        s.text(EDGE + INSET, foot + 52.0, Align2::LEFT_CENTER, "This is a game about real places. It is not advice, and nobody named here has anything to do with it.", s.body(17.0), SOFT);
        back
    }

    /// The pause menu lies beside the map, which stays in view.
    fn pause_page(&mut self, s: &mut Sheet) -> bool {
        let (w, h) = (s.w, s.h);
        let side = 462.0;
        for (x, y, w, h) in [(0.0, 0.0, w, EDGE), (0.0, h - EDGE, w, EDGE), (w - EDGE, 0.0, EDGE, h), (0.0, 0.0, EDGE + side + GAP, h)] {
            s.fill(x, y, w, h, Color32::WHITE);
        }
        let (text, color) = match &self.saves.trouble {
            Some(e) => (format!("This game could not be saved: {e}"), BAD),
            None if self.saves.safe() => ("Your game is saved.".to_owned(), SOFT),
            None => ("This game is not being saved.".to_owned(), SOFT),
        };
        let (told, tall) = s.lines(side - 64.0, &text, s.body(17.0), color);
        let top = 206f32.max(178.0 + tall);
        s.fill(EDGE, EDGE, side, top, PANEL);
        s.heading(EDGE + 32.0, EDGE + 74.0, "Paused", 84.0);
        s.text(EDGE + 32.0, EDGE + 142.0, Align2::LEFT_CENTER, format!("{}, {}", self.site.name, self.village.venture.date()), s.body(19.0), Color32::WHITE);
        s.draw(EDGE + 32.0, EDGE + 160.0, told);
        let mut y = EDGE + top + GAP;
        for (i, name) in ["Back to the game", "Settings", "Sources", "Start over with new luck"].into_iter().enumerate() {
            let high = if i == 0 { 92.0 } else { 76.0 };
            let under = match i {
                2 => "Who made the maps and figures",
                3 if self.menus.sure == Some(name) => "Press again. This game is lost",
                3 if self.saves.safe() => "This game stays in your saved games",
                _ => "",
            };
            if s.wide(s.rect(EDGE, y, side, high), name, under, if i == 0 { 38.0 } else { 30.0 }, if i == 0 { Fill::Hot } else { Fill::Plain(PANEL) }) {
                match i {
                    0 => self.back_to_the_game(),
                    1 => self.go_to(Page::Settings),
                    2 => self.go_to(Page::Sources),
                    _ if self.certain(name) => {
                        let v = &self.holding.projects(&self.village)[0].venture;
                        let first = v.plan;
                        // A plan still being drawn up comes along too.
                        let plan = if self.village.number == 0 && self.village.venture.stage <= Stage::Ready { self.plan } else { Plan { buildings: first.buildings.min(2), ..first } };
                        self.begin(self.seed + 1, Some(plan).filter(|_| v.site.id == Site::deep_creek().id));
                        return false;
                    }
                    _ => {}
                }
            }
            y += high + GAP;
        }
        let end = h - EDGE;
        s.fill(EDGE, y, side, end - y, PANEL);
        for (i, line) in ["Keys", "1 to 0: the dock", "Q and E: turn the map", "Space: run or stop the clock", "Esc: close a panel, or this menu"].into_iter().enumerate() {
            s.text(EDGE + 32.0, y + 34.0 + 28.0 * i as f32, Align2::LEFT_CENTER, line, s.body(18.0), if i == 0 { Color32::WHITE } else { SOFT });
        }
        if s.wide(s.rect(EDGE, end - 76.0, side, 76.0), "Leave to the title screen", "", 30.0, Fill::Plain(RAISED)) {
            self.go_to(Page::Title);
        }
        false
    }

    /// The player's name for the company that owns everything.
    pub fn company(&self) -> &str {
        match self.settings.company.trim() {
            "" => OWNER,
            name => name,
        }
    }
}

/// Every city that the game knows, those that were found last, and whom to thank for its figures and its lots.
fn city_sources() -> Vec<[String; 2]> {
    let found = live::all();
    let all = CityData::all().iter().map(|c| c.0).chain(found.iter().map(|c| c.0));
    all.filter_map(|slug| {
        let data = CityData::named(slug)?;
        let lots = live::lots_credit(Path::new(live::HOME), slug);
        let mut names: Vec<&str> = Vec::new();
        for name in data.credit.split(", ").chain(lots.split(", ")).filter(|n| !n.is_empty()) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        Some([data.name.clone(), names.join(", ")])
    }).collect()
}

/// What a player who begins here has, in round figures.
fn cash(site: &Site) -> String {
    format!("${} million", site.player.cash / 1e6)
}

/// Credits in round figures.
fn worth(credits: f64) -> String {
    if credits < 1e6 { format!("{}k", credits / 1e3) } else { format!("{}M", credits / 1e6) }
}

fn name_box() -> egui::Id {
    egui::Id::new("company name")
}

#[cfg(test)]
mod tests {
    use super::super::settings::Settings;
    use super::super::{Options, Tab};
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use life_towers::site::Account;

    fn window(options: Options, size: [f32; 2]) -> Harness<'static, Real> {
        let mut h = Harness::builder().with_size(size).build_ui_state(|ui, real: &mut Real| real.draw(ui), Real::new(options));
        h.run_steps(3);
        h
    }

    fn title() -> Harness<'static, Real> {
        window(Options { seed: Some(4), page: Some(Page::Title), ..Default::default() }, [1560.0, 960.0])
    }

    fn press(h: &mut Harness<'static, Real>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(3);
    }

    fn page(h: &Harness<'static, Real>) -> Option<Page> {
        h.state().menus.page
    }

    #[test]
    fn a_new_game_begins_with_the_name_and_the_plan_that_were_chosen() {
        let mut h = title();
        assert!(h.query_by_label("Continue").is_none(), "there is no game to go back to yet");
        press(&mut h, "New game");
        press(&mut h, "Build here");
        h.get_by_label("Company name").focus();
        h.run_steps(2);
        h.get_by_label("Company name").type_text("Oak & Sons");
        h.run_steps(2);
        press(&mut h, "Just the numbers");
        press(&mut h, "Big: the old school");
        press(&mut h, "Next: the plan");
        assert_eq!(page(&h), Some(Page::Plan));
        let seed = h.state().menus.seed;
        press(&mut h, "Start with the old school");
        assert_eq!(page(&h), None);
        assert!(h.state().village.venture.plan.keep_school);
        assert_eq!(h.state().seed, seed);
        assert!(!h.state().settings.notes);
        // The project really is the one that was on offer.
        let fresh = offers(Site::deep_creek(), seed)[1];
        assert_eq!(h.state().village.venture.outlook(fresh.plan).cost, fresh.cost);
        press(&mut h, "Money");
        h.get_by_label_contains("Oak & Sons");
    }

    #[test]
    fn the_last_game_can_be_played_again_with_the_same_luck() {
        let mut h = title();
        for label in ["New game", "Build here"] {
            press(&mut h, label);
        }
        // Nothing has been played yet, so there is nothing to play again.
        press(&mut h, "Play my last game again");
        assert!(!h.state().menus.same_luck);
        h.state_mut().settings.last_seed = Some(77);
        for label in ["Play my last game again", "Big: the old school", "Next: the plan", "Start with a clear site"] {
            press(&mut h, label);
        }
        assert_eq!(h.state().seed, 77);
        assert!(!h.state().village.venture.plan.keep_school);
        assert_eq!(h.state().settings.last_seed, Some(77));
    }

    #[test]
    fn a_player_can_start_small_and_start_over_the_same_way() {
        let mut h = title();
        for label in ["New game", "Build here", "Start small"] {
            press(&mut h, label);
        }
        let real = h.state();
        assert_eq!((page(&h), real.site.id.as_str(), real.village.venture.stage), (None, "corner-lot", Stage::Planning));
        assert_eq!(real.village.venture.balance(Account::Holding), usd(Site::corner_lot().player.cash));
        let seed = real.seed;
        press(&mut h, "Menu");
        press(&mut h, "Start over with new luck");
        press(&mut h, "Start over with new luck");
        let real = h.state();
        assert_eq!((page(&h), real.site.id.as_str(), real.seed), (None, "corner-lot", seed + 1));
        // The school is for sale, but out of reach.
        press(&mut h, "Your projects");
        h.get_by(|n| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.contains("For sale: 140"))).click();
        h.run_steps(8);
        h.get_by_label_contains("Not yet: investors want to see your part first");
        press(&mut h, "Start planning it");
        assert_eq!(h.state().holding.projects(&h.state().village).len(), 1);
    }

    #[test]
    fn a_game_waits_behind_the_menus_and_goes_on_as_before() {
        let mut h = window(Options { seed: Some(5), until: Some("building".into()), ..Default::default() }, [1560.0, 960.0]);
        h.state_mut().running = true;
        h.run_steps(2);
        press(&mut h, "Menu");
        let (day, cash) = (h.state().village.venture.day, h.state().village.venture.balance(Account::Holding));
        h.run_steps(20);
        for label in ["Settings", "Back", "Leave to the title screen", "Settings", "Back"] {
            press(&mut h, label);
        }
        assert_eq!(page(&h), Some(Page::Title));
        assert_eq!((h.state().village.venture.day, h.state().village.venture.balance(Account::Holding)), (day, cash), "time stands still in the menus");
        press(&mut h, "Continue");
        assert_eq!(page(&h), None);
        assert!(h.state().running && h.state().village.venture.day >= day);
    }

    #[test]
    fn a_game_is_not_lost_by_one_wrong_click() {
        let mut h = window(Options { seed: Some(5), until: Some("building".into()), page: Some(Page::Paused), ..Default::default() }, [1560.0, 960.0]);
        press(&mut h, "Start over with new luck");
        assert!(page(&h) == Some(Page::Paused) && h.state().seed == 5);
        press(&mut h, "Leave to the title screen");
        press(&mut h, "Quit");
        assert!(!h.state().menus.wants_to_quit());
        press(&mut h, "Quit");
        assert!(h.state().menus.wants_to_quit());
        h.state_mut().go_to(Page::Paused);
        h.run_steps(2);
        press(&mut h, "Start over with new luck");
        press(&mut h, "Start over with new luck");
        assert!(page(&h).is_none() && h.state().seed == 6 && h.state().village.venture.stage == Stage::Planning);
    }

    #[test]
    fn escape_shuts_a_panel_first_and_then_opens_and_shuts_the_pause_menu() {
        let mut h = window(Options { seed: Some(5), tab: Some(Tab::Money), ..Default::default() }, [1560.0, 960.0]);
        for wanted in [None, Some(Page::Paused), None] {
            h.key_press(Key::Escape);
            h.run_steps(3);
            assert_eq!(page(&h), wanted);
            assert!(h.state().tab.is_none());
        }
    }

    #[test]
    fn every_setting_can_be_changed_and_changes_the_game() {
        let mut h = window(Options { seed: Some(5), page: Some(Page::Settings), ..Default::default() }, [1560.0, 960.0]);
        for label in ["Text in the game: Largest", "Camera: Jump", "Names on the map: Never", "Stop the clock: For all news", "Notes that explain: Off", "Window: Full screen"] {
            press(&mut h, label);
        }
        assert_eq!(h.state().settings, Settings { text: 30, jump: true, names: Names::Never, all_news: true, notes: false, full_screen: true, ..Default::default() });
        h.state_mut().go_to(Page::Paused);
        h.run_steps(2);
        press(&mut h, "Back to the game");
        press(&mut h, "Neighbors");
        assert!(h.query_by_label_contains("It sways the council's vote").is_none());
        h.state_mut().settings.notes = true;
        h.run_steps(2);
        h.get_by_label_contains("It sways the council's vote");
        // The camera is there at once.
        h.state_mut().goal.far = 900.0;
        h.run_steps(1);
        assert_eq!(h.state().eye.far, 900.0);
        // The clock stops for the first news, whatever it is.
        let real = h.state_mut();
        real.village.venture.submit().unwrap();
        let told = real.village.venture.news.len();
        real.running = true;
        for _ in 0..2000 {
            real.step_once();
            if real.village.venture.news.len() > told {
                break;
            }
        }
        assert!(real.village.venture.news.len() > told && !real.running);
    }

    #[test]
    fn every_screen_fits_the_smallest_and_a_very_wide_window() {
        let mut hidden = Vec::new();
        for size in [[1100.0, 640.0], [2560.0, 1080.0], [1200.0, 1000.0]] {
            for open in [Page::Title, Page::Place, Page::Company, Page::Plan, Page::Saved, Page::Settings, Page::Sources, Page::Paused] {
                let h = window(Options { seed: Some(5), page: Some(open), ..Default::default() }, size);
                let all = Rect::from_min_size(Pos2::ZERO, size.into()).expand(1.0);
                for node in h.get_all_by(|n| matches!(n.role(), egui::accesskit::Role::Button | egui::accesskit::Role::RadioButton)) {
                    let button = node.rect();
                    assert!(all.contains_rect(button), "{open:?} at {size:?}: {button:?}");
                    for shape in &h.output().shapes {
                        let Shape::Text(t) = &shape.shape else { continue };
                        let text = t.visual_bounding_rect().intersect(shape.clip_rect);
                        if !t.galley.text().is_empty() && button.shrink(2.0).intersects(text) && !button.expand(1.0).contains_rect(text) {
                            hidden.push(format!("{open:?} at {size:?}: {:?} runs under a button", t.galley.text()));
                        }
                    }
                }
            }
        }
        assert!(hidden.is_empty(), "{hidden:#?}");
    }

    #[test]
    fn both_menus_lead_to_the_sources_and_those_to_the_web() {
        let mut h = window(Options { seed: Some(5), page: Some(Page::Paused), ..Default::default() }, [1560.0, 960.0]);
        for from in [Page::Paused, Page::Title] {
            assert_eq!(page(&h), Some(from));
            press(&mut h, "Sources");
            assert_eq!(page(&h), Some(Page::Sources));
            h.get_by_label_contains("© OpenStreetMap contributors").click();
            let mut to = Vec::new();
            for _ in 0..4 {
                h.step();
                to.extend(h.output().platform_output.commands.iter().filter_map(|c| if let egui::OutputCommand::OpenUrl(o) = c { Some(o.url.clone()) } else { None }));
            }
            assert_eq!(to, ["https://www.openstreetmap.org/copyright"]);
            press(&mut h, "Back");
            if from == Page::Paused {
                press(&mut h, "Leave to the title screen");
            }
        }
    }

    /// The maps do not say who made them, so all of it has to be readable here.
    #[test]
    fn every_source_can_be_read_in_any_window() {
        for size in [[1100.0, 640.0], [1280.0, 720.0], [1366.0, 768.0], [1560.0, 960.0], [1920.0, 1080.0], [2560.0, 1080.0], [2560.0, 1440.0], [1200.0, 1000.0]] {
            let h = window(Options { seed: Some(5), page: Some(Page::Sources), ..Default::default() }, size);
            let shapes = || h.output().shapes.iter().map(|s| &s.shape);
            let texts: Vec<(Rect, &str)> = shapes().filter_map(|s| if let Shape::Text(t) = s && !t.galley.text().is_empty() { Some((t.visual_bounding_rect(), t.galley.text())) } else { None }).collect();
            let panels: Vec<Rect> = shapes().filter_map(|s| if let Shape::Rect(r) = s && r.fill == PANEL { Some(r.rect) } else { None }).collect();
            for text in sources::all().iter().flat_map(|p| &p.from).flat_map(|s| [&s.what, &s.who, &s.terms]).filter(|t| !t.is_empty()) {
                let mut all = texts.iter().filter(|t| t.1 == text).peekable();
                assert!(all.peek().is_some(), "{text:?} is not there at {size:?}");
                for (at, _) in all {
                    assert!(panels.iter().any(|p| p.shrink(4.0).contains_rect(*at)), "{text:?} leaves its panel at {size:?}: {at:?}");
                    assert!(texts.iter().all(|t| t.0 == *at || !t.0.expand2(vec2(6.0, 0.0)).intersects(*at)), "{text:?} touches other text at {size:?}");
                }
            }
            for (slug, name) in CityData::all() {
                h.get_by_label(name);
                for who in [&CityData::named(slug).unwrap().credit, life_towers::site::lots::credit(slug)].iter().flat_map(|c| c.split(", ")) {
                    assert!(h.query_all_by_label_contains(who).next().is_some(), "{name}: {who}");
                }
            }
        }
    }
}
