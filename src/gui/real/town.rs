//! The whole city on one map: who lives and works where, how full the roads are, and which
//! lots are empty.

use std::path::Path;

use bevy_egui::egui::{self, Color32, Mesh, Pos2, RichText, Sense, Shape, Stroke, vec2};
use life_towers::city::{City, CityData, Lot, LotUse, Place, Zone};
use life_towers::live;
use life_towers::site::lots::{self, No};
use life_towers::site::map::{Point, inside};
use life_towers::site::{Holding, Offer, Plan, Site, Village, usd};

use super::super::office::note;
use super::super::theme;
use super::dock::{DOCK, TOP, WARN};
use super::find::{self, Done, Find};
use super::kit::triangulate;
use super::projects::start_button;
use super::screens::money;
use super::work;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Show {
    #[default]
    People,
    Jobs,
    Roads,
    Services,
}

impl Show {
    const ALL: [(Show, &'static str, &'static str); 4] = [
        (Show::People, "People", "People on each square kilometer. Lighter is more."),
        (Show::Jobs, "Jobs", "Jobs on each square kilometer. Lighter is more."),
        (Show::Roads, "Roads", "How long a drive takes on the busiest road nearby. Red is slow."),
        (Show::Services, "Services", "People for each school, clinic and city office, next to when you started. Red is more crowded, blue is less."),
    ];
}

/// Land of a town in neighborhoods that are mostly outside it.
const EDGE: Color32 = Color32::from_rgb(0x45, 0x45, 0x4a);

/// Width and height of the map.
const MAP: egui::Vec2 = vec2(570.0, 500.0);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pick {
    Zone(usize),
    Lot(usize),
}

#[derive(Default)]
pub struct Town {
    pub open: bool,
    /// The city on the map, if it is another than the one the project on screen is in.
    visit: Option<&'static str>,
    /// The city that everything below was worked out for.
    drawn: String,
    show: Show,
    lots: bool,
    pick: Option<Pick>,
    /// Triangles of every neighborhood and its outline, and triangles of the land at the edge of town.
    cut: Vec<Vec<[usize; 3]>>,
    lines: Vec<Vec<Point>>,
    edge: Vec<Vec<[usize; 3]>>,
    /// What part of the land the map shows.
    frame: [Point; 2],
    /// People and jobs per square kilometer that get the lightest color.
    dense: [f64; 2],
    /// Which lots have room for something, by their place in the list. Working that out for all
    /// of them takes a second or so, so it happens on the side.
    fits: Vec<bool>,
    looking: Option<std::sync::Mutex<std::sync::mpsc::Receiver<Vec<bool>>>>,
    /// What could be built on the lot that was clicked, and the month that was worked out in.
    offer: Option<(usize, (u32, bool), Box<Result<Site, No>>)>,
    /// Finding another city.
    find: Find,
    /// A company or a job that was clicked.
    pub asked: Option<work::Pick>,
}

/// A place of the player's on the map, or one where a company needs a building.
struct Pin {
    at: [f32; 2],
    name: String,
    /// What to open when it is clicked. The player's own places open nothing.
    opens: Option<work::Pick>,
    offered: bool,
}

/// What the player asks for on the map.
enum Want {
    Nothing,
    Build(Box<Site>),
    /// A list of empty lots, where there is none.
    Lots,
}

/// 12345.6 as "12,346".
pub fn count(n: f64) -> String {
    let digits = format!("{:.0}", n.max(0.0));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// How many there are on a square kilometer where it is busy: only one neighborhood in twenty has
/// more. So the colors tell as much about a small town as about a big city. Rounded to two digits,
/// because the player reads it.
fn busy(city: &City, of: impl Fn(&Zone) -> f64) -> f64 {
    let mut all: Vec<f64> = city.data.zones.iter().filter(|z| z.inside).map(|z| of(z) / z.km2.max(0.05)).collect();
    all.sort_by(f64::total_cmp);
    let most = all.get(all.len().saturating_sub(1) * 19 / 20).map_or(1.0, |d| d.max(1.0));
    let digit = 10f64.powf(most.log10().floor() - 1.0);
    (most / digit).round() * digit
}

/// An outline to draw. Where it turns back on itself, the line would shoot out across the map.
fn blunt(ring: &[Point]) -> Vec<Point> {
    let mut ring = ring.to_vec();
    let back = |r: &[Point], i: usize| {
        let [a, b, c] = [r[(i + r.len() - 1) % r.len()], r[i], r[(i + 1) % r.len()]].map(|p| vec2(p[0], p[1]));
        let (to, on) = (b - a, c - b);
        to.dot(on) <= -0.97 * to.length() * on.length()
    };
    while ring.len() > 3 && let Some(i) = (0..ring.len()).find(|&i| back(&ring, i)) {
        ring.remove(i);
    }
    ring
}

/// The part of the map that shows the town: its lower left and upper right corner. Some neighborhoods reach far out
/// into empty land, and Honolulu has islands a thousand miles away.
fn frame(data: &CityData) -> [Point; 2] {
    let zones = || data.zones.iter().filter(|z| z.outline.len() > 3);
    let range = |all: &mut dyn Iterator<Item = &Point>, k: usize| all.fold([f32::MAX, f32::MIN], |r, p| [r[0].min(p[k]), r[1].max(p[k])]);
    let [x, y] = [0, 1].map(|k| {
        // Between which two nearly everybody lives and works.
        let mut all: Vec<(f64, f64)> = zones().map(|z| (z.at[k], z.people + z.all_jobs)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let most: f64 = all.iter().map(|z| z.1).sum();
        let up_to = |share: f64| all.iter().scan(0.0, |sum, z| { *sum += z.1; Some((*sum, z.0)) }).find(|s| s.0 >= share * most).map_or(0.0, |s| s.1) as f32;
        let mut parts = vec![[up_to(0.005), up_to(0.995)]];
        if !data.limits.is_empty() {
            parts.push(range(&mut data.limits.iter().flatten(), k));
        }
        // A little of what is around them can be seen too.
        parts.into_iter().fold(range(&mut zones().flat_map(|z| &z.outline), k), |r, [low, high]| {
            let more = 0.15 * (high - low) + 0.5;
            [r[0].max(low - more), r[1].min(high + more)]
        })
    });
    [[x[0], y[0]], [x[1], y[1]]]
}

fn slower(queue: f64) -> String {
    if queue < 1.05 { "no queues".to_owned() } else { format!("drives take {:.0}% longer than on an empty road", 100.0 * (queue - 1.0)) }
}

/// A city's empty lots. The lists may not be shared, so not everybody has them.
pub fn list(slug: &str) -> Vec<Lot> {
    let Some(file) = lots_file(slug) else { return Vec::new() };
    let data = CityData::named(slug).expect("a city that the game knows");
    data.lots(&file).inspect_err(|e| eprintln!("{e}")).unwrap_or_default()
}

/// The list of a city's empty lots, if there is one. Tests bring their own.
fn lots_file(slug: &str) -> Option<std::path::PathBuf> {
    let file = Path::new(live::HOME).join(slug).join("lots.csv");
    (!cfg!(test) && file.exists()).then_some(file)
}

/// A city that came with the game or was found, by the name of its folder.
pub fn by_slug(slug: &str) -> Option<&'static str> {
    CityData::all().iter().map(|c| c.0).chain(live::all().into_iter().map(|c| c.0)).find(|c| *c == slug)
}

/// The town without its state or country.
fn short(name: &str) -> &str {
    name.split(',').next().unwrap_or(name)
}

impl Town {
    /// `visit` is the city to look at, if not the one the player builds in.
    pub fn new(open: bool, visit: Option<&'static str>) -> Town {
        Town { open, visit, lots: true, ..Town::default() }
    }

    /// Open the page for finding another city, with these words typed in.
    pub fn look_for(&mut self, words: &str, wait: bool) {
        self.find = Find::with(words, wait);
    }

    /// Show the city of the project on screen again.
    pub fn come_home(&mut self) {
        self.visit = None;
    }

    /// Pick a lot by its number in the list.
    pub fn point_at(&mut self, slug: &str, city: &City, id: &str) {
        self.turn_to(slug);
        self.pick = city.lots.iter().position(|l| l.id == id).map(Pick::Lot);
    }

    /// See what has come of looking for a city. Returns what the player should hear about it.
    pub fn news(&mut self, ctx: &egui::Context, holding: &mut Holding, here: &Village) -> Option<String> {
        let (slug, text) = match self.find.look(ctx)? {
            Done::City(Ok(slug)) => (slug, format!("{} is on the city map now.", CityData::named(slug)?.name)),
            Done::Lots(slug, Ok(())) => {
                holding.found_lots(here, slug, list(slug));
                (slug, format!("The empty lots in {} are on the city map now.", CityData::named(slug)?.name))
            }
            Done::Towns(_) => return None,
            Done::City(Err(_)) => return Some("The city you looked for could not be made. The city map says more.".into()),
            Done::Lots(..) => return Some("The empty lots could not be found. The city map says more.".into()),
        };
        // Everything on the map is worked out again.
        self.drawn.clear();
        self.visit = Some(slug);
        Some(text)
    }

    /// Forget what was worked out for another city. Returns whether there was one.
    fn turn_to(&mut self, slug: &str) -> bool {
        if self.drawn == slug {
            return false;
        }
        (self.drawn, self.pick, self.offer, self.looking) = (slug.to_owned(), None, None, None);
        self.cut.clear();
        self.fits.clear();
        true
    }

    fn color(&self, city: &City, i: usize) -> Color32 {
        let (z, p) = (&city.data.zones[i], &city.places[i]);
        let km2 = z.km2.max(0.05);
        match self.show {
            Show::People => theme::sequential((p.households * z.people_per_home() / km2 / self.dense[0]).sqrt() as f32),
            Show::Jobs => theme::sequential((p.jobs / km2 / self.dense[1]).sqrt() as f32),
            Show::Roads => theme::diverging(-((p.queue - 1.0) / 1.0).min(1.0) as f32),
            Show::Services => theme::diverging(((1.0 - p.crowding) / 0.2).clamp(-1.0, 1.0) as f32),
        }
    }

    /// Find the lots that have room for something.
    fn look(&mut self, ctx: &egui::Context, city: &City, name: &str) {
        if self.fits.len() == city.lots.len() {
            return;
        }
        let Some(work) = &self.looking else {
            let (send, receive) = std::sync::mpsc::channel();
            let (lots, name, ctx) = (city.lots.clone(), name.to_owned(), ctx.clone());
            std::thread::spawn(move || {
                let _ = send.send(lots.iter().map(|l| lots::fits(&name, l)).collect());
                ctx.request_repaint();
            });
            self.looking = Some(receive.into());
            return;
        };
        if let Ok(found) = work.lock().unwrap().try_recv() {
            self.fits = found;
        }
    }

    /// Returns the site if the player wants to build on a lot.
    pub fn draw(&mut self, ctx: &egui::Context, holding: &mut Holding, here: &Village, offers: &[Offer]) -> Option<Site> {
        if !self.open {
            return None;
        }
        let home = here.venture.site.city.as_str();
        let slug = self.visit.unwrap_or(home);
        let new = self.turn_to(slug);
        holding.open(here, slug, || list(slug));
        // The list can be newer than the game.
        if new && holding.city_named(slug).is_some_and(|c| c.lots.is_empty()) {
            let lots = list(slug);
            if !lots.is_empty() {
                holding.found_lots(here, slug, lots);
            }
        }
        let holding = &*holding;
        let city = holding.city_named(slug).expect("it was just opened");
        if self.cut.is_empty() {
            self.cut = city.data.zones.iter().map(|z| if z.outline.len() > 3 { triangulate(&z.outline) } else { Vec::new() }).collect();
            self.lines = city.data.zones.iter().map(|z| blunt(&z.outline)).collect();
            self.edge = city.data.limits.iter().map(|ring| triangulate(ring)).collect();
            self.frame = frame(&city.data);
            self.dense = [busy(city, |z| z.people), busy(city, |z| z.all_jobs)];
        }
        self.look(ctx, city, slug);
        // Another builder can take it in the same month.
        let now = |i: usize| (city.month, city.lots[i].taken.is_some());
        if let Some(Pick::Lot(i)) = self.pick
            && self.offer.as_ref().is_none_or(|o| (o.0, o.1) != (i, now(i)))
        {
            self.offer = Some((i, now(i), Box::new(holding.on_lot_in(slug, here, &city.lots[i]))));
        }
        let small = |p: [f64; 2]| p.map(|v| v as f32);
        let own = holding.projects(here).into_iter().filter(|v| v.venture.site.city == slug).map(|v| Pin { at: small(city.spot(v.spot)), name: v.venture.site.name.clone(), opens: None, offered: false });
        let jobs = holding.jobs.running().filter(|j| j.offer.city == slug).map(|j| Pin { at: small(j.offer.at), name: j.offer.client.clone(), opens: Some(work::Pick::Job(j.number)), offered: false });
        let asked = offers.iter().filter(|o| o.city == slug).map(|o| Pin { at: small(o.at), name: format!("Wanted: {}", o.kind.name()), opens: Some(work::Pick::Offer(o.city.clone(), o.month)), offered: true });
        let mine: Vec<Pin> = asked.chain(jobs).chain(own).collect();
        let mut want = Want::Nothing;
        let mut open = true;
        let title = if self.find.open { "Find another city" } else { &city.data.name };
        egui::Window::new(title).id("town".into()).open(&mut open).collapsible(false).default_size([860.0, 600.0]).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.5 * (TOP + 12.0 - DOCK))).show(ctx, |ui| {
            self.cities(ui, slug);
            ui.separator();
            if self.find.open {
                ui.set_min_size(MAP + vec2(258.0, 0.0));
                if let Some(slug) = self.find.draw(ui) {
                    self.visit = Some(slug);
                }
                return;
            }
            ui.horizontal(|ui| {
                for (show, name, tip) in Show::ALL {
                    ui.selectable_value(&mut self.show, show, name).on_hover_text(tip);
                }
                ui.separator();
                let free = city.free_lots().count();
                ui.add_enabled(free > 0, egui::Checkbox::new(&mut self.lots, format!("Empty lots ({})", count(free as f64))));
                if self.fits.len() == city.lots.len() && free > 0 {
                    let good = city.lots.iter().zip(&self.fits).filter(|(l, f)| l.taken.is_none() && **f).count();
                    note(ui, format!("You could build on {} of them, the larger dots. Orange is for shops, green for homes.", count(good as f64)));
                }
            });
            let tip = Show::ALL.iter().find(|s| s.0 == self.show).unwrap().2;
            let lightest = match self.show {
                Show::People | Show::Jobs => format!(" The lightest has {} or more.", count(self.dense[(self.show == Show::Jobs) as usize])),
                _ => String::new(),
            };
            note(ui, format!("{tip}{lightest}{}", if city.data.limits.is_empty() { "" } else { " Gray is the edge of town." }));
            ui.horizontal_top(|ui| {
                self.map(ui, city, &mine);
                ui.vertical(|ui| {
                    ui.set_width(250.0);
                    // Never taller than the map, or the window would reach below the dock.
                    egui::ScrollArea::vertical().id_salt((slug, format!("{:?}", self.pick))).max_height(MAP.y).show(ui, |ui| want = self.facts(ui, holding, here, slug));
                });
            });
        });
        self.open = open;
        match want {
            Want::Build(site) => return Some(*site),
            Want::Lots => {
                if let Some(slug) = by_slug(slug) {
                    self.find.lots(ctx, slug, &city.data.name);
                }
            }
            Want::Nothing => {}
        }
        None
    }

    /// The cities one can look at: those that come with the game, those that were found, and the way to more.
    fn cities(&mut self, ui: &mut egui::Ui, slug: &str) {
        ui.horizontal(|ui| {
            let shown = |other: &str| slug == other && !self.find.open;
            let mut go = None;
            for (other, name) in CityData::all() {
                if ui.selectable_label(shown(other), RichText::new(short(name)).strong()).on_hover_text(name).clicked() {
                    go = Some(*other);
                }
            }
            let found = live::all();
            if !found.is_empty() {
                let here = found.iter().find(|f| shown(f.0)).map_or_else(|| format!("{} more", found.len()), |f| short(f.1).to_owned());
                egui::ComboBox::from_id_salt("found").selected_text(RichText::new(here).strong()).show_ui(ui, |ui| {
                    for (other, name) in found {
                        if ui.selectable_label(shown(other), name).clicked() {
                            go = Some(other);
                        }
                    }
                });
            }
            let find = self.find.busy().map_or_else(|| "Find a city".to_owned(), |what| format!("Looking for {what}"));
            if ui.selectable_label(self.find.open, RichText::new(find).strong()).on_hover_text("Any town in the world can become a city in the game.").clicked() {
                self.find.open = !self.find.open;
            }
            if go.is_some() {
                (self.visit, self.find.open) = (go, false);
            }
        });
    }

    fn map(&mut self, ui: &mut egui::Ui, city: &City, mine: &[Pin]) {
        let (r, painter) = ui.allocate_painter(MAP, Sense::click());
        painter.rect_filled(r.rect, 4.0, theme::SURFACE);
        let zones = &city.data.zones;
        let place = |l: &Lot| [l.at[0] as f32, l.at[1] as f32];
        // Every lot has to be on the map, and so has every project.
        let points = || city.lots.iter().map(place).chain(mine.iter().map(|m| m.at));
        let low = points().fold(self.frame[0], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
        let high = points().fold(self.frame[1], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
        let area = r.rect.shrink(12.0);
        let k = (area.width() / (high[0] - low[0])).min(area.height() / (high[1] - low[1]));
        let mid = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
        let at = |p: [f32; 2]| area.center() + vec2((p[0] - mid[0]) * k, (mid[1] - p[1]) * k);
        let back = |p: Pos2| [(p.x - area.center().x) / k + mid[0], mid[1] - (p.y - area.center().y) / k];
        let fill = |ring: &[Point], cut: &[[usize; 3]], color: Color32| {
            let mut mesh = Mesh::default();
            ring.iter().for_each(|&p| mesh.colored_vertex(at(p), color));
            cut.iter().for_each(|t| mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32));
            painter.add(Shape::mesh(mesh));
        };
        city.data.limits.iter().zip(&self.edge).for_each(|(ring, cut)| fill(ring, cut, EDGE));
        for (i, z) in zones.iter().enumerate().filter(|(_, z)| z.outline.len() > 3) {
            fill(&z.outline, &self.cut[i], self.color(city, i));
        }
        for (i, ring) in self.lines.iter().enumerate().filter(|(_, r)| r.len() > 2) {
            let line = if self.pick == Some(Pick::Zone(i)) { Stroke::new(2.0, Color32::WHITE) } else { Stroke::new(0.6, theme::GLYPH_INK) };
            painter.add(Shape::closed_line(ring.iter().map(|&p| at(p)).collect(), line));
        }
        let spot = |l: &Lot| at(place(l));
        if self.lots {
            for (i, l) in city.lots.iter().enumerate().filter(|(_, l)| l.taken.is_none()) {
                let color = if l.used_for == LotUse::Shops { theme::SERIES_B } else { theme::SERIES_C };
                let picked = self.pick == Some(Pick::Lot(i));
                let good = self.fits.get(i).is_some_and(|f| *f);
                painter.circle_filled(spot(l), if picked { 5.0 } else if good { 2.2 + 0.5 * (2.5 * l.hectares as f32).sqrt().min(5.0) } else { 0.9 }, color);
                if picked {
                    painter.circle_stroke(spot(l), 6.5, Stroke::new(2.0, Color32::WHITE));
                }
            }
        }
        let click = r.interact_pointer_pos().filter(|_| r.clicked());
        let lot = click.and_then(|p| {
            let near = city.lots.iter().enumerate().filter(|(_, l)| self.lots && l.taken.is_none() && spot(l).distance(p) < 6.0);
            near.min_by(|a, b| spot(a.1).distance(p).total_cmp(&spot(b.1).distance(p))).map(|(i, _)| Pick::Lot(i))
        });
        let mut clicked = None;
        for pin in mine {
            let (mine, color) = (at(pin.at), if pin.offered { Color32::WHITE } else { theme::MINE });
            if pin.offered {
                painter.circle(mine, 5.0, theme::GLYPH_INK, Stroke::new(2.0, color));
            } else {
                painter.circle(mine, if pin.opens.is_some() { 4.5 } else { 6.0 }, color, Stroke::new(1.5, theme::GLYPH_INK));
            }
            let g = painter.layout_no_wrap(pin.name.clone(), egui::FontId::proportional(13.0), color);
            let label = egui::Rect::from_min_size(mine + vec2(10.0, -9.0), g.size()).expand2(vec2(4.0, 1.0));
            painter.rect_filled(label, 3.0, Color32::from_black_alpha(190));
            painter.galley(label.min + vec2(4.0, 1.0), g, color);
            // Lots under a name can still be picked.
            if click.is_some_and(|p| label.contains(p) && lot.is_none() || mine.distance(p) < 8.0) {
                clicked = pin.opens.clone().or(clicked);
            }
        }
        if clicked.is_some() {
            self.asked = clicked;
        } else if let Some(p) = click {
            let zone = || zones.iter().position(|z| z.outline.len() > 3 && inside(back(p), &z.outline)).map(Pick::Zone);
            self.pick = lot.or_else(zone);
        }
    }

    fn facts(&self, ui: &mut egui::Ui, holding: &Holding, here: &Village, slug: &str) -> Want {
        let Some(city) = holding.city_named(slug) else { return Want::Nothing };
        let project = (slug == here.venture.site.city).then_some(here.spot);
        let mut want = Want::Nothing;
        let row = |ui: &mut egui::Ui, name: &str, value: String| {
            ui.label(RichText::new(name).color(theme::TEXT_SECONDARY));
            ui.label(value);
            ui.end_row();
        };
        // A lot's own facts need the room.
        if !matches!(self.pick, Some(Pick::Lot(_))) {
            ui.strong("The city today");
            egui::Grid::new("city").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                row(ui, "People", count(city.people()));
                row(ui, "Homes", count(city.total(|p| p.homes)));
                row(ui, "Jobs", count(city.total(|p| p.jobs)));
                let out = 100.0 * (1.0 - city.work());
                row(ui, "Work", if out > 0.5 { format!("{out:.0}% fewer jobs per home than at the start") } else { "about as easy to find as at the start".into() });
            });
            if let Some(found) = live::named(slug) {
                find::sources(ui, found, self.pick.is_none() && project.is_none());
            }
            ui.add_space(10.0);
        }
        let zone = match self.pick {
            Some(Pick::Lot(i)) => {
                let l = &city.lots[i];
                ui.strong("Empty lot");
                ui.label(format!("{}, meant for {}.", city.data.land.of(l.hectares), if l.used_for == LotUse::Shops { "shops or offices" } else { "homes" }));
                match self.offer.as_ref().filter(|o| o.0 == i).map(|o| &*o.2) {
                    Some(Ok(site)) => {
                        let plan = Plan::first(site);
                        let room = match (plan.buildings, plan.townhomes) {
                            (0, n) => format!("{n} homes"),
                            (1, _) => format!("1 building, {} sq ft", count(plan.floor_space(site))),
                            (n, _) => format!("{n} buildings, {} sq ft", count(plan.floor_space(site))),
                        };
                        ui.label(RichText::new(&site.address).strong());
                        egui::Grid::new("lot").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                            row(ui, "Room for", room);
                            row(ui, "Land, a guess", money(usd(site.land.price)));
                            row(ui, "Whole project", money(plan.budget(site).total()));
                            row(ui, "You bring about", money(holding.your_part(here, site)));
                            if plan.buildings > 0 {
                                row(ui, "Shops rent for", format!("${:.0} per sq ft", site.shops.rent));
                            } else {
                                row(ui, "Homes sell for", money(usd(site.townhomes.price)));
                            }
                        });
                        if start_button(ui, holding, here, site, "Start planning here") {
                            want = Want::Build(Box::new(site.clone()));
                        }
                        note(ui, if live::named(slug).is_none_or(live::Found::has_real_lots) { "The lot is real, but nobody has said it is for sale." } else { "This is open ground on the map. Nobody has said it is a lot, or for sale." });
                        if !lots::note(slug).is_empty() {
                            note(ui, lots::note(slug));
                        }
                    }
                    Some(Err(no)) => {
                        ui.label(RichText::new(no.to_string()).color(WARN));
                    }
                    None => {}
                }
                ui.add_space(6.0);
                l.zone
            }
            Some(Pick::Zone(i)) => i,
            None => match project {
                Some(p) => city.zone_of(p),
                None => {
                    note(ui, if city.lots.is_empty() { "You have no project here yet." } else { "You have no project here yet. Click a lot to see what you could build on it." });
                    return self.no_list(ui, city, slug);
                }
            },
        };
        let (z, p): (_, &Place) = (&city.data.zones[zone], &city.places[zone]);
        ui.strong(if project.is_some_and(|p| zone == city.zone_of(p)) { "The neighborhood around your site" } else { "This neighborhood" });
        egui::Grid::new("zone").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
            row(ui, "People", count(p.households * z.people_per_home()));
            row(ui, "Homes", format!("{}, room for {} more", count(p.homes), count(p.allowed - p.homes)));
            row(ui, "Typical income", format!("{}{} a year", city.data.currency, count(z.income)));
            row(ui, "Jobs", count(p.jobs));
        });
        ui.label(format!("Up to {} cars a day: {}.", count(p.cars), slower(p.queue)));
        ui.label(match p.crowding {
            c if c > 1.02 => format!("Schools and clinics are {:.0}% more crowded than at the start.", 100.0 * (c - 1.0)),
            c if c < 0.98 => format!("Schools and clinics have {:.0}% more room than at the start.", 100.0 * (1.0 - c)),
            _ => "Schools and clinics are about as crowded as at the start.".into(),
        });
        if let Some(v) = city.votes.iter().rev().find(|v| v.zone == zone) {
            ui.label(format!("The council last said {} to more homes here, {}.", if v.yes { "yes" } else { "no" }, match (city.month - v.month) / 12 {
                0 => "less than a year ago".to_owned(),
                1 => "a year ago".to_owned(),
                n => format!("{n} years ago"),
            }));
        }
        match want {
            Want::Nothing => self.no_list(ui, city, slug),
            want => want,
        }
    }

    /// Say so if there is no empty lot to show.
    fn no_list(&self, ui: &mut egui::Ui, city: &City, slug: &str) -> Want {
        if !city.lots.is_empty() {
            return Want::Nothing;
        }
        ui.add_space(8.0);
        if lots_file(slug).is_some() {
            note(ui, "The game found no empty lot here that has room for a project.");
            return Want::Nothing;
        }
        note(ui, "This copy of the game has no list of empty lots for this city.");
        if self.find.busy().is_none() && ui.button("Look for empty lots").clicked() { Want::Lots } else { Want::Nothing }
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use life_towers::live::names::Towns;
    use life_towers::site::Stage;

    use super::super::tests::lot;
    use super::super::{Options, Real};
    use super::*;

    /// From the map of the city to a finished street of homes, with a second project beside the first.
    #[test]
    fn a_player_can_find_a_lot_on_the_city_map_and_build_on_it() {
        let mut real = Real::new(Options { seed: Some(5), city: true, ..Default::default() });
        real.holding.list_lots(&real.village, vec![lot(LotUse::Shops), lot(LotUse::Homes)]);
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
        h.run_steps(3);
        fn press(h: &mut Harness<'static, Real>, label: &str) {
            h.get_by_label_contains(label).click();
            h.run_steps(4);
        }
        h.state_mut().town.pick = Some(Pick::Lot(1));
        h.run_steps(3);
        press(&mut h, "Start planning here");
        let real = h.state();
        assert!(!real.town.open && real.site.lot.is_some() && real.land.is_some());
        assert_eq!((real.village.number, real.village.venture.stage, real.village.venture.plan.buildings), (1, Stage::Planning, 0));
        let homes = real.village.venture.plan.townhomes;
        assert!(homes >= 6);
        press(&mut h, "Make an offer");
        for _ in 0..8 * 365 {
            if h.state().village.venture.stage == Stage::Ready {
                h.run_steps(3);
                press(&mut h, "Sign the loan and build");
            }
            if h.state().village.venture.stage == Stage::Sold {
                break;
            }
            h.state_mut().running = false;
            h.state_mut().step_once();
            if h.state().village.venture.day % 90 == 0 {
                h.run_steps(1);
            }
        }
        h.run_steps(3);
        h.get_by_label_contains(&format!("All {homes} homes are sold"));
        // The lot is gone from the map, and the other one is still there.
        let real = h.state_mut();
        assert_eq!(real.holding.city(&real.village).free_lots().map(|l| l.used_for).collect::<Vec<_>>(), [LotUse::Shops]);
        (real.town.open, real.town.pick) = (true, Some(Pick::Lot(1)));
        h.run_steps(3);
        h.get_by_label_contains("Somebody has already taken it");
        h.state_mut().town.pick = Some(Pick::Lot(0));
        h.run_steps(3);
        press(&mut h, "Start planning here");
        for tab in super::super::Tab::ALL {
            h.state_mut().tab = Some(tab);
            h.run_steps(2);
        }
        assert_eq!(h.state().village.venture.site.townhomes.most, 0);
    }

    /// The city map leads to other cities, and a project can begin there.
    #[test]
    fn a_player_can_go_to_another_city_and_build_there() {
        let mut real = Real::new(Options { seed: Some(5), city: true, ..Default::default() });
        let mut far = lot(LotUse::Shops);
        far.at = CityData::named("durham-nc").unwrap().local([35.9615, -78.9560]);
        far.zone = CityData::named("durham-nc").unwrap().zone_at(far.at);
        real.holding.open(&real.village, "durham-nc", || vec![far]);
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
        h.run_steps(3);
        h.get_by_label_contains("The neighborhood around your site");
        for (slug, name) in CityData::all() {
            h.get_by_label(name.split(',').next().unwrap()).click();
            h.run_steps(4);
            assert_eq!(h.state().town.drawn, *slug);
            assert_eq!(h.query_by_label_contains("You have no project here yet").is_none(), *slug == "chesapeake-va");
        }
        h.get_by_label("Durham").click();
        h.run_steps(4);
        h.state_mut().town.pick = Some(Pick::Lot(0));
        h.run_steps(3);
        h.get_by_label_contains("Start planning here").click();
        h.run_steps(4);
        let real = h.state();
        assert_eq!((real.site.city.as_str(), real.village.number, real.town.open), ("durham-nc", 1, false));
        assert_eq!(real.holding.city(&real.village).free_lots().count(), 0);
        // The map opens in the city of whichever project is on screen.
        for (project, slug) in [(None, "durham-nc"), (Some("Deep Creek Village"), "chesapeake-va")] {
            if let Some(name) = project {
                h.get_by_label("Your projects").click();
                h.run_steps(4);
                h.get_by(|n| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.contains(name))).click();
                h.run_steps(8);
            }
            h.state_mut().town.open = true;
            h.run_steps(3);
            assert_eq!(h.state().town.drawn, slug);
            h.state_mut().town.open = false;
            h.run_steps(3);
        }
    }

    /// The made-up town in `tests/found/` under a name that no other test uses, with the longest thanks there are.
    fn found(slug: &str, name: &str) -> &'static live::Found {
        let thanks = "WorldPop, Overture Maps Foundation, OpenStreetMap contributors, World Bank, GeoNames";
        let text = |file: &str| std::fs::read_to_string(format!("tests/found/oakfield-xx/{file}")).unwrap().replace("Nobody: this town is made up", thanks).replace("Oakfield, Nowhere", name);
        live::add(live::Found::read(slug, &text("city.json"), &text("prices.toml"), &text("about.json")).unwrap())
    }

    fn lots(data: &CityData) -> Vec<Lot> {
        data.lots(Path::new("tests/found/oakfield-xx/lots.csv")).unwrap()
    }

    fn towns() -> std::sync::Arc<Towns> {
        let row = |id: u32, name: &str, region: &str| format!("{id}\t{name}\t{name}\t\t43.6\t-116.2\tP\tPPL\tUS\t\t{region}\t\t\t\t{}\t\t800\tEtc/UTC\t2026-01-01\n", 50_000 / id);
        Towns::read(&[row(1, "Oakfield", "NY"), row(2, "Oakfield", "WI"), row(3, "Durham", "NC")].concat(), "US.NY\tNew York\nUS.WI\tWisconsin\nUS.NC\tNorth Carolina\n", "US\tUSA\t840\tUS\tUnited States\n").into()
    }

    /// The player types a name, waits a little, and builds in a town that nobody had thought of.
    #[test]
    fn a_player_can_find_any_town_and_build_there() {
        let real = Real::new(Options { seed: Some(5), city: true, ..Default::default() });
        let slug = "oakfield-ny";
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
        h.run_steps(3);
        h.get_by_label("Find a city").click();
        h.run_steps(3);
        h.get_by_label_contains("Fetching the names of all towns");
        h.state_mut().town.find.answer(Done::Towns(Ok(towns())));
        h.run_steps(3);
        h.get_by_role(egui::accesskit::Role::TextInput).type_text("oakf");
        h.run_steps(4);
        h.get_by_label("New York, United States");
        h.get_by_label("Wisconsin, United States");
        assert!(h.query_by_label_contains("North Carolina").is_none());
        h.get_all_by_label("Make this city").next().unwrap().click();
        h.run_steps(3);
        h.get_by_label("Looking for Oakfield, New York");
        // The game goes on, and the player can look at something else.
        h.get_by_label("Durham").click();
        h.run_steps(4);
        assert_eq!(h.state().town.drawn, "durham-nc");
        h.state_mut().town.open = false;
        h.state_mut().step_once();
        h.run_steps(2);

        let data = &found(slug, "Oakfield, New York").data;
        h.state_mut().town.find.answer(Done::City(Ok(slug)));
        let real = h.state_mut();
        real.holding.open(&real.village, slug, || lots(data));
        h.run_steps(3);
        assert!(h.state().status.contains("is on the city map now"));
        h.state_mut().town.open = true;
        h.run_steps(4);
        assert_eq!(h.state().town.drawn, slug);
        // It says what is known about the town, and how well.
        h.get_by_label("What this city is made from");
        h.get_by_label("a guess");
        h.get_by_label("from a map");
        h.get_by_label_contains("It stays as it was on that day");
        h.state_mut().town.pick = Some(Pick::Lot(0));
        h.run_steps(4);
        h.get_by_label_contains("The lot is real");
        h.get_by_label("Start planning here").click();
        h.run_steps(4);
        let real = h.state();
        assert_eq!((real.site.city.as_str(), real.village.number, real.town.open), (slug, 1, false));
        assert!(real.site.address.ends_with("Oakfield, New York"));

        // From another city the list of those that were found leads back.
        h.state_mut().town.open = true;
        h.run_steps(3);
        h.get_by_label("Leland").click();
        h.run_steps(4);
        h.get_all_by_role(egui::accesskit::Role::ComboBox).find(|n| n.accesskit_node().value().is_some_and(|v| v.ends_with(" more"))).unwrap().click();
        h.run_steps(3);
        h.get_by_label("Oakfield, New York").click();
        h.run_steps(4);
        assert_eq!(h.state().town.drawn, slug);
    }

    #[test]
    fn a_town_that_could_not_be_made_says_so_and_can_be_tried_again() {
        let real = Real::new(Options { seed: Some(5), city: true, ..Default::default() });
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
        h.run_steps(3);
        h.get_by_label("Find a city").click();
        h.run_steps(3);
        // Without the web there is not even a list of towns.
        h.state_mut().town.find.answer(Done::Towns(Err("https://example.com: no answer".into())));
        h.run_steps(3);
        h.get_by_label_contains("This did not work: the list of towns. Check that you are online");
        h.get_by_label("Try again").click();
        h.run_steps(3);
        h.state_mut().town.find.answer(Done::Towns(Ok(towns())));
        h.run_steps(3);
        h.get_by_role(egui::accesskit::Role::TextInput).type_text("nowhere at all");
        h.run_steps(4);
        h.get_by_label_contains("No town by that name");
        // One that comes with the game is not made again.
        h.state_mut().town.find.type_in("Durham");
        h.run_steps(4);
        h.get_by_label("Go there").click();
        h.run_steps(4);
        assert_eq!((h.state().town.drawn.as_str(), h.state().town.find.open), ("durham-nc", false));
        h.get_by_label("Find a city").click();
        h.run_steps(3);
        h.state_mut().town.find.type_in("oakfield, wisconsin");
        h.run_steps(4);
        h.get_by_label("Make this city").click();
        h.run_steps(3);
        h.state_mut().town.find.answer(Done::City(Err("hardly anybody lives there".into())));
        h.run_steps(3);
        h.get_by_label("This did not work: Oakfield, Wisconsin. The reason: hardly anybody lives there.");
        assert!(h.state().status.contains("could not be made"));
        assert_eq!(h.state().town.drawn, "durham-nc");
    }

    /// The lists of lots do not come with the game, so it can look for them itself.
    #[test]
    fn a_player_can_look_for_empty_lots_where_there_is_no_list() {
        let real = Real::new(Options { seed: Some(5), city: true, ..Default::default() });
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
        h.run_steps(3);
        h.get_by_label("Leland").click();
        h.run_steps(4);
        h.get_by_label("Look for empty lots").click();
        h.run_steps(3);
        h.get_by_label("Looking for Empty lots in Leland, North Carolina");
        h.state_mut().town.find.answer(Done::Lots("leland-nc", Ok(())));
        h.run_steps(4);
        assert_eq!((h.state().town.drawn.as_str(), h.state().town.find.open), ("leland-nc", false));
        assert!(h.state().status.contains("The empty lots in Leland, North Carolina are on the city map now."));
    }

    #[test]
    fn an_outline_that_turns_back_on_itself_loses_only_its_spikes() {
        let square = vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        assert_eq!(blunt(&square), square);
        // There and back, a needle, and the same point twice.
        assert_eq!(blunt(&[[0.0, 0.0], [4.0, 0.0], [9.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]), square);
        assert_eq!(blunt(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [2.1, 4.0], [2.0, 9.0], [1.9, 4.0], [0.0, 4.0], [0.0, 4.0]]).len(), 6);
    }

    #[test]
    fn the_map_shows_the_town_and_not_the_empty_land_far_around_it() {
        for (slug, _) in CityData::all() {
            let data = CityData::named(slug).unwrap();
            let [low, high] = frame(data);
            // At least a part of every neighborhood is there to be clicked.
            for z in data.zones.iter().filter(|z| z.outline.len() > 3) {
                assert!(z.outline.iter().any(|p| (0..2).all(|k| (low[k]..=high[k]).contains(&p[k]))), "{slug}: {} is not on the map", z.id);
            }
        }
        // Hardly anybody lives on an island far away that belongs to the town.
        let mut data = CityData::read(&std::fs::read_to_string("tests/found/oakfield-xx/city.json").unwrap()).unwrap();
        let before = frame(&data);
        let far = &mut data.zones[0];
        (far.at, far.people, far.all_jobs) = ([900.0, -400.0], 4.0, 0.0);
        far.outline.iter_mut().for_each(|p| *p = [p[0] + 902.0, p[1] - 398.0]);
        data.limits.push(data.zones[0].outline.clone());
        let after = frame(&data);
        assert!((0..2).all(|k| (0..2).all(|c| (before[c][k] - after[c][k]).abs() < 1.0)), "{before:?}, {after:?}");
    }

    /// Also with all there is to say about a lot.
    #[test]
    fn the_city_map_stays_clear_of_the_dock() {
        let mut real = Real::new(Options { seed: Some(5), city: true, ..Default::default() });
        for (slug, _) in CityData::all() {
            let data = CityData::named(slug).unwrap();
            let at = data.zones.iter().position(|z| z.inside && z.outline.len() > 3).unwrap();
            let mut lots = vec![lot(LotUse::Shops), lot(LotUse::Homes)];
            lots.iter_mut().for_each(|l| (l.at, l.zone) = (data.zones[at].at, at));
            if *slug == real.site.city {
                real.holding.list_lots(&real.village, lots);
            } else {
                real.holding.open(&real.village, slug, || lots);
            }
        }
        // One that was found has more to say about itself.
        let long = found("oakfield-long", "Oakfield, Long Island");
        real.holding.open(&real.village, &long.slug, || lots(&long.data));
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
        h.run_steps(3);
        for (slug, name) in CityData::all().iter().map(|c| (c.0, c.1.as_str())).chain([(long.slug.as_str(), long.data.name.as_str())]) {
            if slug == long.slug {
                h.state_mut().town.visit = Some(slug);
            } else {
                h.get_by_label(short(name)).click();
            }
            h.run_steps(4);
            // Each city has colors of its own, so the player has to be told what they stand for.
            h.get_by_label_contains(&format!("The lightest has {} or more.", count(h.state().town.dense[0])));
            assert_eq!(h.query_by_label_contains("Gray is the edge of town.").is_some(), !CityData::named(slug).unwrap().limits.is_empty());
            for pick in [None, Some(Pick::Lot(0)), Some(Pick::Lot(1))] {
                h.state_mut().town.pick = pick;
                h.run_steps(4);
                let window = h.get_by_label(name).rect();
                assert!(window.height() > MAP.y && window.top() > TOP && window.bottom() < 960.0 - DOCK, "{slug}, {pick:?}: {window:?}");
                if pick.is_some() {
                    let start = h.get_by_label_contains("Start planning here").rect();
                    assert!(window.contains_rect(start), "{slug}, {pick:?}: the button is at {start:?}");
                }
            }
        }
    }

    /// The most there is to say about a lot must not push the button behind the dock.
    #[test]
    fn a_lot_out_of_reach_says_why_and_leaves_its_button_in_sight() {
        let mut real = Real::new(Options { seed: Some(5), small: true, city: true, ..Default::default() });
        let mut large = lot(LotUse::Homes);
        large.ring.iter_mut().for_each(|p| *p = [3.0 * p[0], 9.0 + 3.0 * (p[1] - 9.0)]);
        large.hectares *= 9.0;
        real.holding.list_lots(&real.village, vec![large]);
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
        h.state_mut().town.pick = Some(Pick::Lot(0));
        h.run_steps(4);
        h.get_by_label_contains("Not yet: investors want to see your part first");
        let free = egui::Rect::from_min_max(Pos2::ZERO, egui::pos2(1560.0, 960.0 - super::super::dock::DOCK));
        for part in ["Start planning here", "The neighborhood around your site"] {
            let at = h.get_by_label_contains(part).rect();
            assert!(free.contains_rect(at), "{part}: {at:?}");
        }
        h.get_by_label("Start planning here").click();
        h.run_steps(4);
        assert_eq!(h.state().holding.projects(&h.state().village).len(), 1);
    }
}
