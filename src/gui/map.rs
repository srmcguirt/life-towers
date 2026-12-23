//! The player's side of the city view: where the camera is, what the pointer does, and the
//! words and signs laid over the picture. The picture itself is in [`super::city`].

use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use life_towers::config::NS;
use life_towers::evolve::{TRAIT_NAMES, TRAIT_RANGE, describe};
use life_towers::people::{self, Person};
use life_towers::property::Fit;
use life_towers::{ActionError, Health, NUM_SECTORS, Sector, TowerWorld, business_name, credits};

use super::office::{demand_scores, family_name, in_words, lesson_text, place as place_name, years};
use super::theme::{self, thousands};

/// Bays of street between two towers.
pub const GAP: f32 = 2.0;
/// Room for a tower's name above its roof, in points.
const HEADER: f32 = 46.0;
/// Families that get a colour of their own.
const FAMILIES: usize = 7;
/// Days for which a lesson shows as a line on the map.
const LESSON_DAYS: u64 = 15;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Layer {
    Sector,
    Family,
    Trait,
    Profit,
    LoadFactor,
    Runway,
    Headcount,
    Age,
    Unmet,
    Demand,
    Supply,
    Served,
    Rent,
    LeaseLeft,
    Condition,
    FitOut,
    Travel,
    Elevator,
    FootTraffic,
    Stigma,
}

impl Layer {
    pub const ALL: [Layer; 20] = [
        Layer::Sector,
        Layer::Family,
        Layer::Trait,
        Layer::Profit,
        Layer::LoadFactor,
        Layer::Runway,
        Layer::Headcount,
        Layer::Age,
        Layer::Unmet,
        Layer::Demand,
        Layer::Supply,
        Layer::Served,
        Layer::Rent,
        Layer::LeaseLeft,
        Layer::Condition,
        Layer::FitOut,
        Layer::Travel,
        Layer::Elevator,
        Layer::FootTraffic,
        Layer::Stigma,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Layer::Sector => "Tenants by trade",
            Layer::Family => "Families (who descends from whom)",
            Layer::Trait => "Traits",
            Layer::Profit => "Profit per day (10-day average)",
            Layer::Runway => "Savings (days of fixed costs)",
            Layer::Travel => "Minutes from the street",
            Layer::LoadFactor => "Demand won vs capacity",
            Layer::Headcount => "Employees",
            Layer::Age => "Age of business (days)",
            Layer::Unmet => "Unmet demand (birth pressure)",
            Layer::Demand => "Demand field",
            Layer::Supply => "Supply field",
            Layer::Served => "Share of demand served",
            Layer::Rent => "Rent asked per bay per day",
            Layer::LeaseLeft => "Years left on the lease",
            Layer::Condition => "Condition of the space",
            Layer::FitOut => "Fitted out for",
            Layer::Elevator => "Elevator load",
            Layer::FootTraffic => "Foot traffic",
            Layer::Stigma => "Vacancy stigma",
        }
    }

    /// Layers that show one trade's field at a time.
    pub fn per_sector(self) -> bool {
        matches!(self, Layer::Unmet | Layer::Demand | Layer::Supply | Layer::Served)
    }

    /// Layers where a colour names something rather than measuring it.
    fn named(self) -> bool {
        matches!(self, Layer::Sector | Layer::FitOut | Layer::Family)
    }

    pub fn shows_trade_chip(self) -> bool {
        !matches!(self, Layer::Sector | Layer::FitOut | Layer::Family)
    }

    fn diverging(self) -> bool {
        matches!(self, Layer::Profit | Layer::LoadFactor)
    }

    pub fn from_name(name: &str) -> Option<Layer> {
        let key = name.to_ascii_lowercase();
        Layer::ALL.into_iter().find(|l| format!("{l:?}").to_ascii_lowercase() == key)
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Tool {
    Inspect,
    BuildSuite,
    BuildFloor,
    Seed,
}

pub struct View {
    pub layer: Layer,
    pub layer_sector: usize,
    pub layer_trait: usize,
    pub tool: Tool,
    pub seed_sector: Sector,
    /// Points per bay; 0 fits the whole city in the window.
    pub zoom: f32,
    pub use_sprites: bool,
    pub show_people: bool,
    pub selected: Option<usize>,
    /// Points per bay as drawn, whether fitted or chosen.
    pub cell: f32,
    /// What is in the middle of the window, in bays along the street and floors up.
    pub centre: Vec2,
    /// Where the city shows on screen.
    pub rect: Rect,
    pub crowd: Vec<Person>,
    pub cars: Vec<people::Car>,
    pub people_drawn: usize,
    /// The largest families. One keeps its colour for as long as it stays among them.
    pub families: [Option<(u64, u32)>; FAMILIES],
    values: Vec<Option<f32>>,
    scale: f32,
    /// The player has moved the camera, so leave it where it is.
    moved: bool,
    last_painted: Option<usize>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            layer: Layer::Sector,
            layer_sector: 0,
            layer_trait: 0,
            tool: Tool::Inspect,
            seed_sector: Sector::TechStartup,
            zoom: 0.0,
            use_sprites: true,
            show_people: true,
            selected: None,
            cell: 16.0,
            centre: Vec2::ZERO,
            rect: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            crowd: Vec::new(),
            cars: Vec::new(),
            people_drawn: 0,
            families: [None; FAMILIES],
            values: Vec::new(),
            scale: 1.0,
            moved: false,
            last_painted: None,
        }
    }
}

impl View {
    fn span(world: &TowerWorld) -> f32 {
        world.num_towers as f32 * (world.suites_per_floor as f32 + GAP) - GAP
    }

    /// Settle the zoom and keep the city in sight.
    fn frame(&mut self, world: &TowerWorld, rect: Rect) {
        self.rect = rect;
        let (cols, floors) = (Self::span(world), world.floors as f32);
        let fit = ((rect.width() - 28.0) / cols).min((rect.height() - HEADER - 8.0) / (floors + 0.7)).clamp(2.0, 96.0);
        self.cell = if self.zoom > 0.0 { self.zoom } else { fit };
        if self.zoom == 0.0 || !self.moved {
            // Stand the city on the bottom of the window: that is where most of the life is.
            self.centre = vec2(0.5 * cols, 0.5 * rect.height() / self.cell - 0.6);
            self.moved = false;
            if let Some(v) = self.selected.filter(|&v| self.zoom > 0.0 && v < world.total_suites()) {
                let (t, _, x) = world.coords(v);
                self.centre.x = t as f32 * (world.suites_per_floor as f32 + GAP) + x as f32 + 0.5;
            }
        }
        self.centre = self.centre.clamp(vec2(-2.0, -1.0), vec2(cols + 2.0, floors + 3.0));
    }

    /// Forget what belonged to the last city, and keep the player's settings.
    pub fn start_over(&mut self) {
        (self.selected, self.moved, self.families) = (None, false, [None; FAMILIES]);
    }

    pub fn to_screen(&self, x: f32, y: f32) -> Pos2 {
        self.rect.center() + vec2(x - self.centre.x, self.centre.y - y) * self.cell
    }

    pub fn to_city(&self, p: Pos2) -> Vec2 {
        let d = (p - self.rect.center()) / self.cell;
        vec2(self.centre.x + d.x, self.centre.y - d.y)
    }

    /// The part of the city in sight, in bays and floors.
    pub fn visible(&self) -> Rect {
        let half = 0.5 * self.rect.size() / self.cell;
        Rect::from_center_size(self.centre.to_pos2(), 2.0 * half)
    }

    pub fn wants_to_build(&self) -> bool {
        matches!(self.tool, Tool::BuildSuite | Tool::BuildFloor)
    }

    /// Select an office and bring it into sight.
    pub fn go_to(&mut self, world: &TowerWorld, idx: usize) {
        self.selected = Some(idx);
        let (t, f, x) = world.coords(idx);
        let at = pos2(t as f32 * (world.suites_per_floor as f32 + GAP) + x as f32 + 0.5, f as f32 + 0.5);
        if self.zoom > 0.0 && !self.visible().shrink(1.0).contains(at) {
            self.centre = at.to_vec2();
            self.moved = true;
        }
    }

    /// Zoom to `cell` points per bay, keeping what is under `at` where it is.
    fn zoom_at(&mut self, at: Pos2, cell: f32) {
        let held = self.to_city(at);
        self.cell = cell.clamp(3.0, 128.0);
        self.zoom = self.cell;
        self.moved = true;
        let d = (at - self.rect.center()) / self.cell;
        self.centre = vec2(held.x - d.x, held.y + d.y);
    }

    fn office_rect(&self, world: &TowerWorld, idx: usize) -> Rect {
        let at = world.anchor_of(idx);
        self.bays_rect(world, at, world.bays_of(at).max(1))
    }

    fn bays_rect(&self, world: &TowerWorld, first: usize, bays: usize) -> Rect {
        let (t, f, x) = world.coords(first);
        let left = t as f32 * (world.suites_per_floor as f32 + GAP) + x as f32;
        Rect::from_two_pos(self.to_screen(left, f as f32), self.to_screen(left + bays as f32, f as f32 + 1.0))
    }

    fn suite_at(&self, world: &TowerWorld, p: Pos2) -> Option<usize> {
        let c = self.to_city(p);
        if c.x < 0.0 || c.y < 0.0 || c.y >= world.floors as f32 {
            return None;
        }
        let span = world.suites_per_floor as f32 + GAP;
        let (t, x) = ((c.x / span) as usize, (c.x % span) as usize);
        (t < world.num_towers && x < world.suites_per_floor).then(|| world.idx(t, c.y as usize, x))
    }

    /// Work out what the current layer shows.
    pub fn measure(&mut self, world: &TowerWorld) {
        self.values = if self.layer.named() { Vec::new() } else { (0..world.total_suites()).map(|i| self.value(world, i)).collect() };
        let largest = self.values.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
        self.scale = match self.layer {
            Layer::Served | Layer::Stigma | Layer::Condition | Layer::Trait => 1.0,
            Layer::LoadFactor => largest.clamp(0.25, 1.0),
            _ => largest.max(1e-6),
        };
        if self.layer == Layer::Family {
            self.rank_families(world);
        }
    }

    fn rank_families(&mut self, world: &TowerWorld) {
        let mut sizes: std::collections::HashMap<u64, u32> = std::collections::HashMap::new();
        for line in &world.pop.lineage {
            *sizes.entry(line.family).or_default() += 1;
        }
        let mut order: Vec<(u64, u32)> = sizes.into_iter().filter(|f| f.1 > 1).collect();
        order.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        // Families that have only slipped a little keep their place, so colours stay put.
        let keep = &order[..order.len().min(FAMILIES + 4)];
        for slot in &mut self.families {
            *slot = slot.and_then(|(f, _)| keep.iter().find(|k| k.0 == f).copied());
        }
        for family in &order[..order.len().min(FAMILIES)] {
            if !self.families.iter().flatten().any(|f| f.0 == family.0)
                && let Some(free) = self.families.iter_mut().find(|s| s.is_none())
            {
                *free = Some(*family);
            }
        }
    }

    /// Value shown for a bay on a heat layer, or `None` where the layer has nothing to say.
    fn value(&self, world: &TowerWorld, idx: usize) -> Option<f32> {
        if !world.suite_built[idx] {
            return None;
        }
        let s = self.layer_sector;
        let firm = world.business_at(idx);
        match self.layer {
            Layer::Sector | Layer::FitOut | Layer::Family => None,
            Layer::Trait => firm.map(|i| {
                let (lo, hi) = TRAIT_RANGE[self.layer_trait];
                (world.pop.traits(i).to_array()[self.layer_trait] - lo) / (hi - lo)
            }),
            Layer::LeaseLeft => firm.map(|i| world.lease_left(i) as f32 / 365.0),
            Layer::Condition => Some(world.property.condition[idx]),
            Layer::Profit => firm.map(|i| world.pop.profit_avg[i]),
            Layer::LoadFactor => firm.map(|i| world.pop.load_factor[i] - 1.0),
            Layer::Runway => firm.map(|i| world.pop.runway_days(i).max(0.0)),
            Layer::Travel => Some(world.minutes_from_street(idx)),
            Layer::Headcount => firm.map(|i| world.pop.headcount[i] as f32),
            Layer::Age => firm.map(|i| world.pop.days_open[i] as f32),
            Layer::Unmet => Some((world.sector_demand[idx * NS + s] - world.sector_supply[idx * NS + s]).max(0.0)),
            Layer::Demand => Some(world.sector_demand[idx * NS + s]),
            Layer::Supply => Some(world.sector_supply[idx * NS + s]),
            Layer::Served => (world.demand_raw[idx * NS + s] > 0.0).then(|| world.fill[idx * NS + s]),
            Layer::Rent => Some(world.rent_at(idx)),
            Layer::Elevator => Some(world.elevator_load[world.floor_slot(idx)]),
            Layer::FootTraffic => Some(world.foot_traffic[idx]),
            Layer::Stigma => firm.is_none().then(|| world.stigma[idx]),
        }
    }

    /// Colour of a bay on any layer but the first.
    pub fn heat(&self, world: &TowerWorld, idx: usize) -> Color32 {
        match (self.layer, self.values.get(idx).copied().flatten()) {
            (Layer::FitOut, _) => match world.property.fit[world.anchor_of(idx)] {
                Fit::Shell => theme::VACANT,
                Fit::Shared => theme::SHARED,
                Fit::For(s) => theme::SECTOR_COLORS[s.idx()],
            },
            (Layer::Family, _) => {
                let Some(i) = world.business_at(idx) else { return theme::VACANT };
                let family = world.pop.lineage[i].family;
                let slot = self.families.iter().position(|f| f.is_some_and(|f| f.0 == family));
                slot.map_or(theme::OTHER, |k| theme::SECTOR_COLORS[k])
            }
            (l, Some(v)) if l.diverging() => theme::diverging(v / self.scale),
            (_, Some(v)) => theme::sequential(v / self.scale),
            _ => theme::VACANT,
        }
    }
}

/// Diagonal stripes: somebody is working in here.
fn hatch(painter: &egui::Painter, r: Rect, color: Color32) {
    let painter = painter.with_clip_rect(r.intersect(painter.clip_rect()));
    let (h, step) = (r.height(), (r.height() / 3.0).max(5.0));
    let mut x = r.left() - h + 0.5 * step;
    while x < r.right() {
        painter.line_segment([pos2(x, r.bottom()), pos2(x + h, r.top())], Stroke::new(1.5, color));
        x += step;
    }
}

/// Lay the words and signs over the city and handle the pointer. Returns what a tool did.
pub fn show(ui: &mut egui::Ui, world: &mut TowerWorld, view: &mut View, pictures: bool) -> Option<Result<String, ActionError>> {
    view.measure(world);
    egui::Frame::new().fill(theme::SURFACE).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        legend(ui, view, world);
    });
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    view.frame(world, rect);

    // Drag to move around, scroll or pinch to zoom.
    if response.dragged() && (view.tool != Tool::BuildSuite || !response.dragged_by(egui::PointerButton::Primary)) {
        let d = response.drag_delta() / view.cell;
        if d != Vec2::ZERO {
            view.zoom = view.cell;
            view.moved = true;
            view.centre += vec2(-d.x, d.y);
        }
    }
    if let Some(at) = response.hover_pos() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let by = pinch * (scroll * 0.004).exp();
        if by != 1.0 {
            view.zoom_at(at, view.cell * by);
        }
    }

    let painter = ui.painter_at(rect);
    let cell = view.cell;
    let (nt, nsu) = (world.num_towers, world.suites_per_floor);

    // Names above the roofs.
    for t in 0..nt {
        let built = (0..world.floors).rev().find(|&f| world.floor_built[t * world.floors + f] > 0).map_or(0, |f| f + 1);
        let left = t as f32 * (nsu as f32 + GAP);
        let roof = view.to_screen(left, built as f32) - vec2(0.0, 18.0 * cell / 32.0);
        let elevator = world.elevators[t];
        let (state, color) = match elevator.load {
            l if l >= 1.4 => ("jammed", theme::CRITICAL),
            l if l >= 1.0 => ("crowded", theme::WARNING),
            _ => ("flowing", theme::GOOD),
        };
        if nsu as f32 * cell >= 130.0 {
            painter.text(roof - vec2(0.0, 18.0), Align2::LEFT_BOTTOM, format!("Tower {}", t + 1), FontId::proportional(14.0), Color32::WHITE);
            painter.circle_filled(roof + vec2(4.0, -9.0), 3.5, color);
            let cars = if world.tower_cars[t] == 1 { "car" } else { "cars" };
            painter.text(roof + vec2(12.0, -3.0), Align2::LEFT_BOTTOM, format!("{} {cars}, {:.1} min wait ({state})", world.tower_cars[t], elevator.wait), FontId::proportional(11.5), Color32::from_gray(0xc4));
        } else {
            painter.rect_filled(Rect::from_min_size(roof - vec2(0.0, 5.0), vec2(nsu as f32 * cell, 3.0)), 0.0, color);
        }
    }

    // Signs on the offices.
    let seen = view.visible();
    let glyphs = cell >= 15.0 && match view.layer {
        Layer::Sector => !pictures || !view.use_sprites,
        Layer::FitOut => true,
        _ => false,
    };
    for idx in 0..world.total_suites() {
        if !world.suite_built[idx] || world.anchor_of(idx) != idx || cell < 8.0 {
            continue;
        }
        let r = view.office_rect(world, idx);
        if !rect.intersects(r) || !seen.is_positive() {
            continue;
        }
        let firm = world.business_at(idx);
        if glyphs {
            let trade = if view.layer == Layer::FitOut {
                match world.property.fit[idx] {
                    Fit::For(s) => Some(s.idx()),
                    _ => None,
                }
            } else {
                firm.map(|i| world.pop.sector[i].idx())
            };
            if let Some(k) = trade {
                painter.text(r.center(), Align2::CENTER_CENTER, theme::SECTOR_GLYPHS[k], FontId::monospace((cell * 0.5).min(18.0)), theme::GLYPH_INK);
            }
        }
        if view.layer != Layer::Sector {
            continue;
        }
        if world.property.works[idx] > 0 {
            hatch(&painter, r.shrink(1.0), theme::TEXT_SECONDARY.gamma_multiply(0.7));
        }
        let Some(i) = firm else { continue };
        if !world.pop.is_trading(i) {
            hatch(&painter, r.shrink(1.0), theme::WARNING.gamma_multiply(0.7));
            continue;
        }
        let health = world.health(i);
        if health < Health::Struggling {
            continue;
        }
        let c = r.right_top();
        if health == Health::Failing && cell >= 30.0 {
            let words = painter.layout_no_wrap("CLOSING".to_owned(), FontId::proportional((cell * 0.17).clamp(8.0, 14.0)), Color32::WHITE);
            let sign = Rect::from_min_size(c + vec2(-words.size().x - 10.0, 3.0), words.size() + vec2(6.0, 2.0));
            painter.rect_filled(sign, 1.0, theme::CRITICAL);
            painter.galley(sign.min + vec2(3.0, 1.0), words, Color32::WHITE);
        } else {
            let d = (cell * 0.3).clamp(3.0, 14.0);
            let color = if health == Health::Failing { theme::CRITICAL } else { theme::WARNING };
            painter.add(egui::Shape::convex_polygon(vec![c, c + vec2(0.0, d), c + vec2(-d, 0.0)], color, Stroke::NONE));
        }
    }

    // Who copied whom, for as long as it is news.
    if matches!(view.layer, Layer::Family | Layer::Trait) {
        for i in 0..world.pop.len() {
            let Some(lesson) = world.pop.lineage[i].last.filter(|l| world.tick < l.day + LESSON_DAYS) else { continue };
            if view.layer == Layer::Trait && lesson.what as usize != view.layer_trait {
                continue;
            }
            let Some(j) = lesson.from.and_then(|uid| world.firm_by_uid(uid)) else { continue };
            let (from, to) = (view.office_rect(world, world.pop.suite_idx[j] as usize).center(), view.office_rect(world, world.pop.suite_idx[i] as usize).center());
            painter.line_segment([from, to], Stroke::new(3.0, theme::SURFACE));
            painter.line_segment([from, to], Stroke::new(1.5, Color32::WHITE));
            painter.circle(to, 3.5, Color32::WHITE, Stroke::new(1.0, theme::SURFACE));
        }
    }

    // Offices somebody has applied for.
    let mut waiting: Vec<(usize, usize)> = Vec::new();
    for a in &world.applicants {
        match waiting.iter_mut().find(|w| w.0 == a.office as usize) {
            Some(w) => w.1 += 1,
            None => waiting.push((a.office as usize, 1)),
        }
    }
    for (office, n) in waiting {
        let c = view.office_rect(world, office).center_top() + vec2(0.0, 2.0);
        let radius = (cell * 0.3).clamp(5.0, 10.0);
        painter.circle(c, radius, Color32::WHITE, Stroke::new(1.5, theme::GLYPH_INK));
        if radius >= 6.0 {
            painter.text(c, Align2::CENTER_CENTER, n, FontId::proportional(radius * 1.4), theme::GLYPH_INK);
        }
    }

    if let Some(idx) = view.selected.filter(|&v| v < world.total_suites()) {
        painter.rect_stroke(view.office_rect(world, idx), 1.0, Stroke::new(2.5, Color32::WHITE), StrokeKind::Outside);
    }

    let mut message = None;
    let hovered = response.hover_pos().and_then(|p| view.suite_at(world, p));
    if let Some(idx) = hovered {
        let outline = if view.tool == Tool::BuildFloor {
            let (t, f, _) = world.coords(idx);
            view.bays_rect(world, world.idx(t, f, 0), nsu)
        } else {
            view.office_rect(world, idx)
        };
        painter.rect_stroke(outline, 1.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
        let pressed = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        if response.clicked() || (pressed && view.tool == Tool::BuildSuite && view.last_painted != Some(idx)) {
            view.last_painted = Some(idx);
            message = apply_tool(world, view, idx);
        }
        if !pressed {
            view.last_painted = None;
        }
        if !pressed {
            let (world, view) = (&*world, &*view);
            response.on_hover_ui_at_pointer(|ui| tooltip(ui, world, view, idx));
        }
    }
    message
}

fn apply_tool(world: &mut TowerWorld, view: &mut View, idx: usize) -> Option<Result<String, ActionError>> {
    let (t, f, _) = world.coords(idx);
    let place = place_name(world, idx);
    match view.tool {
        Tool::Inspect => {
            view.selected = Some(idx);
            None
        }
        Tool::BuildSuite => {
            let cost = world.build_cost(idx);
            Some(world.build_suite(idx).map(|()| format!("Building at {place} for {}.", thousands(credits(cost)))))
        }
        Tool::BuildFloor => Some(world.build_floor(t, f).map(|n| format!("Building {n} suites on floor {f} of tower {}.", t + 1))),
        Tool::Seed => {
            let sector = view.seed_sector;
            Some(world.seed_business(idx, sector).map(|_| format!("Placed a {} tenant at {place}.", sector.name())))
        }
    }
}

fn tooltip(ui: &mut egui::Ui, world: &TowerWorld, view: &View, idx: usize) {
    let place = place_name(world, idx);
    ui.set_max_width(300.0);
    let row = |ui: &mut egui::Ui, key: &str, value: String| {
        ui.label(egui::RichText::new(key).color(theme::TEXT_SECONDARY));
        ui.label(value);
        ui.end_row();
    };

    if !world.suite_built[idx] {
        ui.strong("Unbuilt");
        ui.label(egui::RichText::new(place).color(theme::TEXT_SECONDARY));
        match world.can_build(idx) {
            Ok(()) => ui.label(format!("Costs {} to build.", thousands(credits(world.build_cost(idx))))),
            Err(e) => ui.label(format!("Cannot build here: {e}.")),
        };
        return;
    }

    match world.business_at(idx) {
        Some(i) => {
            let p = &world.pop;
            let k = p.sector[i].idx();
            ui.horizontal(|ui| {
                let (r, painter) = ui.allocate_painter(Vec2::splat(12.0), Sense::hover());
                painter.rect_filled(r.rect, 2.0, theme::SECTOR_COLORS[k]);
                ui.strong(business_name(p.uid[i], p.sector[i]));
            });
            ui.label(egui::RichText::new(format!("{}. {place}", p.sector[i].name())).color(theme::TEXT_SECONDARY));
            egui::Grid::new("firm").num_columns(2).spacing([14.0, 2.0]).show(ui, |ui| {
                row(ui, "Employees", format!("{} of {} the office holds", p.headcount[i], world.room(idx)));
                if p.is_trading(i) {
                    row(ui, "Health", world.health(i).name().to_owned());
                    row(ui, "Open for", format!("{} days", p.days_open[i]));
                } else {
                    row(ui, "Opens in", format!("{} days (fitting out)", p.opens_in[i]));
                }
                row(ui, "Cash", format!("{}, enough for {:.0} days", thousands(credits(p.cash_reserve[i])), p.runway_days(i).max(0.0)));
                let firm = &world.cfg.firm;
                let until = |days: u32, every: u32| every - days % every;
                row(ui, "Rent owed", format!("{}, due in {} days", thousands(credits(p.rent_due[i])), until(p.lease_days[i], firm.rent_every)));
                row(ui, "Wages owed", format!("{}, payday in {} days", thousands(credits(p.payroll_due[i])), until(p.days_open[i], firm.payday_every)));
                row(ui, "Sales today", format!("{}, {:.0} customers in person", thousands(credits(p.last_revenue[i])), p.visitors[i]));
                row(ui, "Cost of goods", format!("{:.0}% of sales", 100.0 * world.cfg.sectors.cogs_share[k]));
                row(ui, "Stock", format!("{}{}", thousands(credits(p.inventory[i])), if p.supply[i] < 0.98 * p.labour[i] { " (shelves running empty)" } else { "" }));
                row(ui, "Fixed costs per day", thousands(credits(p.burn[i])));
                row(ui, "Profit per day", format!("{:.0} on average, owner saves {:.0}% of it", p.profit_avg[i], 100.0 * p.savings_rate[i]));
                row(ui, "From the street", format!("{:.1} min", world.minutes_from_street(idx)));
                row(ui, "The space", format!("{}, {:.0}% condition", world.property.fit[idx].name().to_lowercase(), 100.0 * world.property.condition[idx]));
                row(ui, "Suits them", format!("{:+.0}% output", 100.0 * (world.suitability(idx, k) - 1.0)));
                row(ui, "Working time", format!("{:.0}% of the paid day", 100.0 * world.productive_share(idx, k)));
                row(ui, "Capacity", format!("{:.0} credits of sales", p.supply[i]));
                let load = p.load_factor[i];
                let reading = if load > 1.0 { "turning customers away" } else if load < world.cfg.firm.fire_utilization { "idle staff" } else { "balanced" };
                row(ui, "Demand won", format!("{:.0}% of capacity ({reading})", 100.0 * load));
                row(ui, "Own needs met", format!("{:.0}%", 100.0 * p.input_fill[i]));
                let lease = if p.lease[i].rolling { "month to month".to_owned() } else { format!("{} left", years(world.lease_left(i))) };
                row(ui, "Lease", format!("{:.1} a day, {lease}", credits(p.lease[i].rent)));
            });
            let known_for = describe(&p.traits(i));
            let line = &p.lineage[i];
            let words = if known_for.is_empty() { "Ordinary in every way".to_owned() } else { in_words(&known_for) };
            ui.label(format!("{words}. {}, generation {}.", family_name(line.family), line.generation + 1));
            if let Some(text) = lesson_text(world, i) {
                ui.label(egui::RichText::new(text).color(theme::TEXT_SECONDARY));
            }
        }
        None if world.workspace_at(idx).is_some() => {
            let w = world.workspace_at(idx).expect("just checked");
            ui.strong("Shared workspace");
            ui.label(egui::RichText::new(place).color(theme::TEXT_SECONDARY));
            egui::Grid::new("desks").num_columns(2).spacing([14.0, 2.0]).show(ui, |ui| {
                row(ui, "In today", format!("{} of {} desks", w.guests, world.desks(idx)));
                row(ui, "A desk for the day", format!("{:.1}", w.price));
                row(ui, "Profit per day", format!("{:.0} on average", w.profit_avg));
            });
        }
        None => {
            ui.strong(if world.property.works[idx] > 0 { "Building works" } else { "Vacant office" });
            ui.label(egui::RichText::new(place).color(theme::TEXT_SECONDARY));
            egui::Grid::new("vacant").num_columns(2).spacing([14.0, 2.0]).show(ui, |ui| {
                row(ui, "Rent per day", format!("{:.1}", world.office_rent(idx)));
                row(ui, "Size", bays_text(world.bays_of(idx)));
                row(ui, "The space", format!("{}, {:.0}% condition", world.property.fit[idx].name().to_lowercase(), 100.0 * world.property.condition[idx]));
                row(ui, "From the street", format!("{:.1} min", world.minutes_from_street(idx)));
                if world.stigma[idx] > 0.02 {
                    row(ui, "Stigma", format!("{:.0}% (a business failed here)", 100.0 * world.stigma[idx]));
                }
            });
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Customers nobody serves here, in businesses of opening size").color(theme::TEXT_SECONDARY));
            egui::Grid::new("unmet").num_columns(2).spacing([14.0, 2.0]).show(ui, |ui| {
                for (s, score) in demand_scores(world, idx).into_iter().enumerate() {
                    row(ui, Sector::from_idx(s).name(), format!("enough for {score:.1}"));
                }
            });
        }
    }
    if view.layer.per_sector() {
        let s = view.layer_sector;
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(format!(
                "{}: demand {:.2}, supply {:.2}, served {:.0}%",
                Sector::from_idx(s).name(),
                world.sector_demand[idx * NS + s],
                world.sector_supply[idx * NS + s],
                100.0 * world.fill[idx * NS + s]
            ))
            .color(theme::TEXT_SECONDARY),
        );
    }
}

/// A small picture with its name, kept together when the row wraps.
pub fn key(ui: &mut egui::Ui, picture: Vec2, size: f32, label: &str, draw: impl FnOnce(&egui::Painter, Rect)) {
    let color = if size < 12.0 { theme::TEXT_SECONDARY } else { ui.visuals().text_color() };
    let words = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(size), color);
    let height = words.size().y.max(picture.y);
    let (r, painter) = ui.allocate_painter(vec2(picture.x + 5.0 + words.size().x + 9.0, height), Sense::hover());
    draw(&painter, Rect::from_center_size(r.rect.left_center() + vec2(0.5 * picture.x, 0.0), picture));
    painter.galley(pos2(r.rect.left() + picture.x + 5.0, r.rect.center().y - 0.5 * words.size().y), words, color);
}

/// Legend row above the city: chips with names, or the colour scale of the heat layer.
fn legend(ui: &mut egui::Ui, view: &View, world: &TowerWorld) {
    let scale = view.scale;
    let chip = Vec2::splat(14.0);
    let plain = |color: Color32| move |p: &egui::Painter, r: Rect| {
        p.rect_filled(r, 2.0, color);
    };
    let corner = |color: Color32| move |p: &egui::Painter, r: Rect| {
        let c = r.right_top();
        p.rect_filled(r, 2.0, theme::VACANT);
        p.add(egui::Shape::convex_polygon(vec![c, c + vec2(0.0, 8.0), c + vec2(-8.0, 0.0)], color, Stroke::NONE));
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if view.layer == Layer::Family {
            for (k, family) in view.families.iter().enumerate() {
                if let Some((family, size)) = family {
                    key(ui, chip, 13.0, &format!("{}: {size}", family_name(*family)), plain(theme::SECTOR_COLORS[k]));
                }
            }
            key(ui, chip, 13.0, &format!("Smaller families ({} businesses in all)", world.pop.len()), plain(theme::OTHER));
            lesson_key(ui);
        } else if view.layer.named() {
            for k in 0..NUM_SECTORS {
                key(ui, chip, 13.0, Sector::from_idx(k).name(), |p, r| {
                    p.rect_filled(r, 2.0, theme::SECTOR_COLORS[k]);
                    p.text(r.center(), Align2::CENTER_CENTER, theme::SECTOR_GLYPHS[k], FontId::monospace(10.0), theme::GLYPH_INK);
                });
            }
            key(ui, chip, 13.0, "Shared workspace", plain(theme::SHARED));
            if view.layer == Layer::Sector {
                key(ui, chip, 13.0, "Vacant", plain(theme::VACANT));
                key(ui, chip, 13.0, "Fitting out", |p, r| {
                    p.rect_filled(r, 2.0, theme::VACANT);
                    hatch(p, r, theme::WARNING);
                });
                key(ui, chip, 13.0, "Struggling", corner(theme::WARNING));
                key(ui, chip, 13.0, "About to close", corner(theme::CRITICAL));
            } else {
                key(ui, chip, 13.0, "Plain office", plain(theme::VACANT));
            }
            key(ui, chip, 13.0, "Yours", |p, r| {
                p.rect_stroke(r.shrink(1.0), 0.0, Stroke::new(2.0, theme::MINE), StrokeKind::Inside);
            });
        } else {
            let title = match view.layer {
                Layer::Trait => TRAIT_NAMES[view.layer_trait].0.to_owned(),
                layer if layer.per_sector() => format!("{}: {}", layer.name(), Sector::from_idx(view.layer_sector).name()),
                layer => layer.name().to_owned(),
            };
            ui.strong(title);
            ui.add_space(8.0);
            let (lo, hi) = match view.layer {
                Layer::Profit => (format!("loss {}", theme::compact(-scale as f64)), format!("profit {}", theme::compact(scale as f64))),
                Layer::LoadFactor => (format!("{:.0}% (idle)", 100.0 * (1.0 - scale)), format!("{:.0}% (oversubscribed)", 100.0 * (1.0 + scale))),
                Layer::Trait => (TRAIT_NAMES[view.layer_trait].2.to_owned(), TRAIT_NAMES[view.layer_trait].1.to_owned()),
                Layer::Served | Layer::Stigma | Layer::Condition => ("0%".to_owned(), "100%".to_owned()),
                _ => ("0".to_owned(), format!("{scale:.1}")),
            };
            ui.label(egui::RichText::new(lo).color(theme::TEXT_SECONDARY));
            let (r, painter) = ui.allocate_painter(vec2(160.0, 12.0), Sense::hover());
            let steps = 40;
            for i in 0..steps {
                let t = i as f32 / (steps - 1) as f32;
                let color = if view.layer.diverging() { theme::diverging(2.0 * t - 1.0) } else { theme::sequential(t) };
                let x0 = r.rect.left() + r.rect.width() * i as f32 / steps as f32;
                let x1 = r.rect.left() + r.rect.width() * (i + 1) as f32 / steps as f32;
                painter.rect_filled(Rect::from_min_max(Pos2::new(x0, r.rect.top()), Pos2::new(x1 + 0.5, r.rect.bottom())), 0.0, color);
            }
            ui.label(egui::RichText::new(hi).color(theme::TEXT_SECONDARY));
            if view.layer == Layer::Trait {
                lesson_key(ui);
            }
        }
    });
}

fn lesson_key(ui: &mut egui::Ui) {
    key(ui, vec2(26.0, 12.0), 13.0, &format!("copied a neighbour in the last {LESSON_DAYS} days"), |p, r| {
        let (a, b) = (r.left_center() + vec2(2.0, 0.0), r.right_center() - vec2(5.0, 0.0));
        p.line_segment([a, b], Stroke::new(1.5, Color32::WHITE));
        p.circle_filled(b, 3.5, Color32::WHITE);
    });
}

pub fn bays_text(bays: usize) -> String {
    if bays == 1 { "1 bay".to_owned() } else { format!("{bays} bays") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use life_towers::SimConfig;

    #[test]
    fn pointing_and_drawing_agree() {
        let world = TowerWorld::new(SimConfig::default());
        let mut view = View::default();
        for (zoom, rect) in [(0.0, [900.0, 700.0]), (44.0, [900.0, 700.0]), (7.0, [300.0, 900.0])] {
            view.zoom = zoom;
            view.frame(&world, Rect::from_min_size(pos2(318.0, 80.0), rect.into()));
            for idx in (0..world.total_suites()).step_by(37) {
                let at = view.bays_rect(&world, idx, 1).center();
                assert_eq!(view.suite_at(&world, at), Some(idx));
            }
            // Zooming keeps what is under the pointer where it is.
            let at = pos2(500.0, 300.0);
            let before = view.to_city(at);
            view.zoom_at(at, 1.7 * view.cell);
            assert!((view.to_city(at) - before).length() < 1e-3);
        }
    }
}
