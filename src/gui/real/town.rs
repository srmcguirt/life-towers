//! The whole city on one map: who lives and works where, how full the roads are, and which
//! lots are empty.

use std::path::PathBuf;

use bevy_egui::egui::{self, Color32, Mesh, Pos2, RichText, Sense, Shape, Stroke, vec2};
use life_towers::city::{City, CityData, Lot, LotUse, Place, Zone};
use life_towers::site::lots::{self, No};
use life_towers::site::map::{Point, inside};
use life_towers::site::{Holding, Plan, Site, Village, usd};

use super::super::office::note;
use super::super::theme;
use super::dock::{DOCK, TOP, WARN};
use super::kit::triangulate;
use super::projects::start_button;
use super::screens::money;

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
    /// Triangles of every neighborhood, and of the land at the edge of town.
    cut: Vec<Vec<[usize; 3]>>,
    edge: Vec<Vec<[usize; 3]>>,
    /// People and jobs per square kilometer that get the lightest color.
    dense: [f64; 2],
    /// Which lots have room for something, by their place in the list. Working that out for all
    /// of them takes a second or so, so it happens on the side.
    fits: Vec<bool>,
    looking: Option<std::sync::Mutex<std::sync::mpsc::Receiver<Vec<bool>>>>,
    /// What could be built on the lot that was clicked, and the month that was worked out in.
    offer: Option<(usize, u32, Box<Result<Site, No>>)>,
}

/// 12345.6 as "12,346".
fn count(n: f64) -> String {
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

fn slower(queue: f64) -> String {
    if queue < 1.05 { "no queues".to_owned() } else { format!("drives take {:.0}% longer than on an empty road", 100.0 * (queue - 1.0)) }
}

/// A city's empty lots. The lists may not be shared, so not everybody has them.
pub fn list(slug: &str) -> Vec<Lot> {
    let file = PathBuf::from(format!("assets/cities/{slug}/lots.csv"));
    // Tests bring their own.
    if cfg!(test) || !file.exists() {
        return Vec::new();
    }
    let data = CityData::named(slug).expect("a city that comes with the game");
    data.lots(&file).inspect_err(|e| eprintln!("{e}")).unwrap_or_default()
}

impl Town {
    /// `visit` is the city to look at, if not the one the player builds in.
    pub fn new(open: bool, visit: Option<&'static str>) -> Town {
        Town { open, visit, lots: true, ..Town::default() }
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

    /// Forget what was worked out for another city.
    fn turn_to(&mut self, slug: &str) {
        if self.drawn != slug {
            (self.drawn, self.pick, self.offer, self.looking) = (slug.to_owned(), None, None, None);
            self.cut.clear();
            self.fits.clear();
        }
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
    pub fn draw(&mut self, ctx: &egui::Context, holding: &mut Holding, here: &Village) -> Option<Site> {
        if !self.open {
            return None;
        }
        let home = here.venture.site.city.as_str();
        let slug = self.visit.unwrap_or(home);
        self.turn_to(slug);
        holding.open(here, slug, || list(slug));
        let holding = &*holding;
        let city = holding.city_named(slug).expect("it was just opened");
        if self.cut.is_empty() {
            self.cut = city.data.zones.iter().map(|z| if z.outline.len() > 3 { triangulate(&z.outline) } else { Vec::new() }).collect();
            self.edge = city.data.limits.iter().map(|ring| triangulate(ring)).collect();
            self.dense = [busy(city, |z| z.people), busy(city, |z| z.all_jobs)];
        }
        self.look(ctx, city, slug);
        if let Some(Pick::Lot(i)) = self.pick
            && self.offer.as_ref().is_none_or(|o| (o.0, o.1) != (i, city.month))
        {
            self.offer = Some((i, city.month, Box::new(holding.on_lot_in(slug, here, &city.lots[i]))));
        }
        let mine: Vec<(usize, &str)> = holding.projects(here).into_iter().filter(|v| v.venture.site.city == slug).map(|v| (v.spot, v.venture.site.name.as_str())).collect();
        let mut buy = None;
        let mut open = true;
        egui::Window::new(&city.data.name).id("town".into()).open(&mut open).collapsible(false).default_size([860.0, 600.0]).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.5 * (TOP + 12.0 - DOCK))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (other, name) in CityData::all() {
                    let short = name.split(',').next().unwrap_or(name);
                    if ui.selectable_label(slug == *other, RichText::new(short).strong()).on_hover_text(name).clicked() {
                        self.visit = Some(other);
                    }
                }
            });
            ui.separator();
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
                    egui::ScrollArea::vertical().id_salt((slug, format!("{:?}", self.pick))).max_height(MAP.y).show(ui, |ui| buy = self.facts(ui, holding, here, slug));
                });
            });
            note(ui, if city.lots.is_empty() { city.data.credit.clone() } else { format!("{}. Lots: {}", city.data.credit, lots::credit(slug)) });
        });
        self.open = open;
        buy
    }

    fn map(&mut self, ui: &mut egui::Ui, city: &City, mine: &[(usize, &str)]) {
        let (r, painter) = ui.allocate_painter(MAP, Sense::click());
        painter.rect_filled(r.rect, 4.0, theme::SURFACE);
        let zones = &city.data.zones;
        let place = |l: &Lot| [l.at[0] as f32, l.at[1] as f32];
        // Everything the player can click has to be on the map.
        let points = || zones.iter().flat_map(|z| z.outline.iter().copied()).chain(city.lots.iter().map(place));
        let low = points().fold([f32::MAX; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
        let high = points().fold([f32::MIN; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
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
        for (i, z) in zones.iter().enumerate().filter(|(_, z)| z.outline.len() > 3) {
            let line = if self.pick == Some(Pick::Zone(i)) { Stroke::new(2.0, Color32::WHITE) } else { Stroke::new(0.6, theme::GLYPH_INK) };
            painter.add(Shape::closed_line(z.outline.iter().map(|&p| at(p)).collect(), line));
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
        for &(project, name) in mine {
            let [x, y] = city.spot(project);
            let mine = at([x as f32, y as f32]);
            painter.circle(mine, 6.0, theme::MINE, Stroke::new(1.5, theme::GLYPH_INK));
            let g = painter.layout_no_wrap(name.to_owned(), egui::FontId::proportional(13.0), theme::MINE);
            let label = egui::Rect::from_min_size(mine + vec2(10.0, -9.0), g.size()).expand2(vec2(4.0, 1.0));
            painter.rect_filled(label, 3.0, Color32::from_black_alpha(190));
            painter.galley(label.min + vec2(4.0, 1.0), g, theme::MINE);
        }
        if r.clicked()
            && let Some(p) = r.interact_pointer_pos()
        {
            let lot = city.lots.iter().enumerate().filter(|(_, l)| self.lots && l.taken.is_none() && spot(l).distance(p) < 6.0).min_by(|a, b| spot(a.1).distance(p).total_cmp(&spot(b.1).distance(p)));
            let zone = || zones.iter().position(|z| z.outline.len() > 3 && inside(back(p), &z.outline)).map(Pick::Zone);
            self.pick = lot.map(|(i, _)| Pick::Lot(i)).or_else(zone);
        }
    }

    fn facts(&self, ui: &mut egui::Ui, holding: &Holding, here: &Village, slug: &str) -> Option<Site> {
        let city = holding.city_named(slug)?;
        let project = (slug == here.venture.site.city).then_some(here.spot);
        let mut buy = None;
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
                            buy = Some(site.clone());
                        }
                        note(ui, "The lot is real, but nobody has said it is for sale.");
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
                    no_list(ui, city);
                    return None;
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
        no_list(ui, city);
        buy
    }
}

fn no_list(ui: &mut egui::Ui, city: &City) {
    if city.lots.is_empty() {
        ui.add_space(8.0);
        note(ui, "This copy of the game has no list of empty lots for this city. The README says how to make one.");
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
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

    /// Whom to thank for the map has to be readable, also beside all there is to say about a lot.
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
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
        h.run_steps(3);
        for (slug, name) in CityData::all() {
            h.get_by_label(name.split(',').next().unwrap()).click();
            h.run_steps(4);
            // Each city has colors of its own, so the player has to be told what they stand for.
            h.get_by_label_contains(&format!("The lightest has {} or more.", count(h.state().town.dense[0])));
            assert_eq!(h.query_by_label_contains("Gray is the edge of town.").is_some(), !CityData::named(slug).unwrap().limits.is_empty());
            for pick in [None, Some(Pick::Lot(0)), Some(Pick::Lot(1))] {
                h.state_mut().town.pick = pick;
                h.run_steps(4);
                let credit = h.get_by_label_contains(&CityData::named(slug).unwrap().credit).rect();
                let title = h.get_by_label(name).rect();
                assert!(title.top() > TOP && credit.bottom() < 960.0 - DOCK, "{slug}, {pick:?}: from {} to {}", title.top(), credit.bottom());
                if pick.is_some() {
                    let start = h.get_by_label_contains("Start planning here").rect();
                    assert!(start.bottom() < credit.top(), "{slug}, {pick:?}: the button is at {}", start.bottom());
                }
            }
        }
    }

    /// The most there is to say about a lot must not push the credits behind the dock.
    #[test]
    fn a_lot_out_of_reach_says_why_and_leaves_the_credits_in_sight() {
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
        for part in ["Lots: ", "Start planning here", "The neighborhood around your site"] {
            let at = h.get_by_label_contains(part).rect();
            assert!(free.contains_rect(at), "{part}: {at:?}");
        }
        h.get_by_label("Start planning here").click();
        h.run_steps(4);
        assert_eq!(h.state().holding.projects(&h.state().village).len(), 1);
    }
}
