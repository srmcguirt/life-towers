//! The list of the player's projects: which one is on screen, which one needs them, and what
//! else they could buy.

use bevy_egui::egui::{self, RichText};
use life_towers::site::venture::{Account, Venture};
use life_towers::site::{Holding, Plan, Site, Stage, Village};

use std::collections::BTreeSet;
use std::sync::Arc;

use super::dock::{GREEN, RED, Tab, WARN, card, main};
use super::screens::{explain, grey, meter, money, table, title};
use super::{Eye, Real, percents};

/// What a stage is called in this project. A private seller is not the city.
pub fn stage_name(v: &Venture, stage: Stage) -> &'static str {
    match stage {
        Stage::Selection if v.site.land.ready => "Agreeing with the seller",
        Stage::Sold if v.sale == Some(0) => "Finished: every home is sold",
        Stage::Clearing if v.site.land.old_floor_area == 0.0 => "Preparing the ground",
        _ => stage.name(),
    }
}

/// What the player sees first at a new place.
pub fn today(site: &Site) -> String {
    let next = if site.land.ready { "make an offer" } else { "send the plan to the city" };
    format!("This is {} today. Choose what to build, then {next}.", site.address)
}

/// The street address of a place, without its city.
fn street(site: &Site) -> &str {
    site.address.split(',').next().unwrap_or(&site.name)
}

/// Plots for sale that the player could start on today.
pub fn within_reach(holding: &Holding, here: &Village) -> BTreeSet<String> {
    holding.offers(here).iter().filter(|s| holding.can_start(here, s).is_ok()).map(|s| street(s).to_owned()).collect()
}

/// What a project wants from the player, if anything, and whether it is urgent.
fn wants(v: &Venture) -> Option<(String, bool)> {
    if let Some(t) = v.trouble {
        return Some((format!("The bank takes over in {} days", t.until.saturating_sub(v.day)), true));
    }
    let text = match v.stage {
        Stage::Planning if v.site.land.ready => "Make an offer for the land",
        Stage::Planning => "Send your proposal",
        Stage::Refused => "Change the plan and apply again",
        Stage::Ready => "Sign the loan",
        Stage::Open if v.unkept().any(|p| p.due.is_some_and(|d| d <= v.day + 180)) => "A promise is due soon",
        Stage::Open if v.can_refinance() && v.short_of_new_loan() == 0 => "You could take a long-term loan",
        _ => return None,
    };
    Some((text.to_owned(), false))
}

/// The button that starts a project, or why it cannot be started yet.
pub fn start_button(ui: &mut egui::Ui, holding: &Holding, here: &Village, site: &Site, name: &str) -> bool {
    let can = holding.can_start(here, site).is_ok();
    if !can {
        // What their part comes to stands above it.
        ui.label(RichText::new(format!("Not yet: investors want to see your part first, and you have {}.", money(here.venture.balance(Account::Holding)))).color(WARN));
    }
    ui.add_enabled(can, main(name)).clicked()
}

impl Real {
    /// Nothing is left to run once every project has been sold or lost and the last job for others is over.
    pub fn over(&self) -> bool {
        self.holding.projects(&self.village).iter().all(|v| v.venture.stage >= Stage::Sold) && self.holding.jobs.running().next().is_none()
    }

    /// How many projects that are not on screen want something.
    pub fn others_waiting(&self) -> usize {
        self.holding.projects(&self.village).iter().filter(|v| v.number != self.village.number && wants(&v.venture).is_some()).count()
    }

    pub fn projects_card(&mut self, ctx: &egui::Context, screen: egui::Rect) {
        egui::Area::new("projects".into()).order(egui::Order::Middle).fixed_pos(egui::pos2(16.0, 116.0)).constrain(false).show(ctx, |ui| {
            card().show(ui, |ui| {
                ui.set_width(330.0);
                let high = screen.height() - 290.0;
                egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).show(ui, |ui| self.projects_list(ui));
            });
        });
    }

    pub fn projects_list(&mut self, ui: &mut egui::Ui) {
        title(ui, "Your projects");
        let mut go = None;
        for v in self.holding.projects(&self.village) {
            let (number, v) = (v.number, &v.venture);
            if ui.selectable_label(number == self.village.number, RichText::new(&v.site.name).strong()).on_hover_text(&v.site.address).clicked() {
                go = Some(number);
            }
            ui.indent(("project", number), |ui| {
                let loan = if v.debt() > 0 { format!(", owes {}", money(v.debt())) } else { String::new() };
                grey(ui, format!("{}{loan}", stage_name(v, v.stage)));
                if let Some((text, urgent)) = wants(v) {
                    ui.label(RichText::new(text).color(if urgent { RED } else { WARN }));
                }
                if let Some(m) = v.managed().filter(|_| v.has_work()) {
                    grey(ui, format!("{} looks after it", m.name));
                }
            });
        }
        if let Some(text) = self.too_many() {
            ui.label(RichText::new(text).color(WARN));
        }
        let claims = self.holding.claims();
        if claims > 0 {
            let cash = self.village.venture.balance(Account::Holding);
            let line = format!("They share your {}. The others may still need {} of it.", money(cash), money(claims));
            if claims > cash {
                ui.label(RichText::new(line).color(WARN));
            } else {
                grey(ui, line);
            }
        }
        ui.add_space(6.0);
        self.work_list(ui);
        ui.add_space(6.0);
        title(ui, "Build somewhere else");
        let mut buy = None;
        let map = ui.button("Find an empty lot on the city map").clicked();
        for site in self.holding.offers(&self.village) {
            egui::CollapsingHeader::new(format!("For sale: {}", street(&site))).id_salt(&site.id).show(ui, |ui| {
                ui.label(&site.story);
                table(ui, &site.id, [("Whole project", money(Plan::first(&site).budget(&site).total())), ("You bring about", money(self.holding.your_part(&self.village, &site)))]);
                explain(ui, "The bank and investors bring the rest. It gets its own company and its own loan. If it fails, your other projects are safe.");
                if start_button(ui, &self.holding, &self.village, &site, "Start planning it") {
                    buy = Some(site.clone());
                }
            });
        }
        ui.add_space(6.0);
        self.record(ui);
        if let Some(number) = go.filter(|&n| n != self.village.number) {
            self.holding.go(&mut self.village, number);
            self.arrive();
        }
        if let Some(site) = buy {
            self.buy(site);
        }
        if map {
            (self.town.open, self.work.open, self.listing) = (true, false, false);
        }
    }

    /// What the player has shown so far, and what investors ask of them for it.
    fn record(&self, ui: &mut egui::Ui) {
        title(ui, "Your record");
        let (r, player) = (self.holding.record(&self.village, self.site), &self.site.player);
        let most = player.proven.last().map_or(0.0, |p| p[0]);
        let of = if (r.points as f64) < most { format!(" of {most:.0}") } else { String::new() };
        meter(ui, r.points as f64 / most, GREEN, format!("{}{of} points", r.points));
        let count = |n: u32| n.to_string();
        let mut rows = vec![("Your part of the money".to_owned(), format!("{:.0}%", 100.0 * player.asks(r.points)))];
        if let Some([points, share]) = player.proven.iter().find(|p| r.points < p[0] as i32) {
            rows.push((format!("With {points:.0} points"), format!("{:.0}%", 100.0 * share)));
        }
        rows.extend([("Places opened".to_owned(), count(r.opened)), ("Building loans paid off".to_owned(), count(r.paid)), ("Partners here who trust you".to_owned(), count(r.partners))]);
        if r.lost > 0 {
            rows.push(("Places lost".to_owned(), count(r.lost)));
        }
        if r.jobs > 0 {
            rows.push(("Buildings for others".to_owned(), count(r.jobs)));
        }
        table(ui, "record", rows);
        let t = &self.holding.jobs.rules.trust;
        explain(ui, format!("Your part is what you pay of the money the bank does not lend. Investors pay the rest. Each of these is a point, and a place the bank takes costs {}. Buildings for others give a point for every {}, up to {}.", -self.site.record.lost, t.points, t.most));
    }

    /// Begin a project on this land, and look at it.
    pub fn buy(&mut self, site: Site) {
        let plan = Plan::first(&site);
        if let Err(no) = self.holding.start(&mut self.village, site) {
            self.status = format!("Not done: {no}.");
            return;
        }
        self.village.venture.revise(plan).expect("a new project can have any plan");
        self.arrive();
        self.running = false;
    }

    /// Show the project that has just come on screen.
    pub fn arrive(&mut self) {
        let v = &self.village.venture;
        self.site = v.site;
        let was_home = self.land.as_ref().zip(self.home.as_ref()).is_some_and(|(a, b)| Arc::ptr_eq(a, b));
        self.land = v.site.lot.as_ref().map_or(self.home.clone(), |l| Some(self.maps.land(&v.site.city, l, false)));
        self.plan = v.plan;
        self.planned = (self.plan, v.day / 30, percents(&self.village));
        self.outlook = v.outlook(self.plan);
        self.slump = v.slump_odds(self.plan);
        (self.preview, self.sure, self.listing) = (false, false, false);
        (self.layer, self.placing, self.shop) = (None, None, None);
        self.tab = (v.stage <= Stage::Ready).then_some(if v.site.shops.most > 0 { Tab::Shops } else { Tab::Homes });
        self.goal = Eye::over(self.site);
        self.town.come_home();
        // Between two maps there is nothing to glide over.
        if v.site.lot.is_some() || !was_home {
            self.eye = self.goal;
        }
        self.asked = self.holding.asks(&self.village, self.site);
        self.known.extend(within_reach(&self.holding, &self.village));
        self.status = match v.news.last() {
            None => today(self.site),
            Some((day, text)) if v.day <= day + 30 => text.clone(),
            // Older news may not be true any more.
            Some(_) => String::new(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::super::Options;
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn window(options: Options) -> Harness<'static, Real> {
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), Real::new(options));
        h.run_steps(3);
        h
    }

    fn press(h: &mut Harness<'static, Real>, label: &str) -> (String, Stage, String) {
        // A name can also stand in a heading, so look among the buttons only.
        h.get_by(|n| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.contains(label))).click();
        h.run_steps(8);
        (h.state().site.id.clone(), h.state().village.venture.stage, h.state().status.clone())
    }

    /// The first place and people who trust the player open the way to the second.
    #[test]
    fn a_player_who_started_small_hears_when_the_school_is_within_reach() {
        let mut h = window(Options { seed: Some(5), small: true, until: Some("open".into()), ..Default::default() });
        assert!(h.state().known.is_empty(), "the school is still too much");
        let real = h.state_mut();
        real.village.venture.partners.trust = [70.0; 5];
        real.running = true;
        real.step_once();
        assert!(!real.running && real.status.contains("Investors trust you more") && real.status.contains("You have your part for 140 George Washington Hwy N now"), "{}", real.status);
        real.running = true;
        real.step_once();
        assert!(real.running, "once is enough: {}", real.status);
        real.running = false;
        press(&mut h, "Your projects");
        press(&mut h, "For sale: 140");
        let (id, stage, status) = press(&mut h, "Start planning it");
        assert_eq!((id.as_str(), stage, h.state().village.number), ("deep-creek", Stage::Planning, 1), "{status}");
    }

    #[test]
    fn news_is_only_told_again_while_it_is_new() {
        let mut real = Real::new(Options { seed: Some(5), until: Some("building".into()), ..Default::default() });
        real.arrive();
        assert_eq!(Some(&real.status), real.village.venture.news.last().map(|n| &n.1));
        real.village.venture.day += 31;
        real.arrive();
        assert_eq!(real.status, "");
    }

    #[test]
    fn a_player_can_buy_a_second_lot_and_switch_between_projects() {
        let mut h = window(Options { seed: Some(5), until: Some("building".into()), ..Default::default() });
        let mut press = |label: &str| press(&mut h, label);
        press("Your projects");
        press("For sale: 136 George Washington");
        let (id, stage, _) = press("Start planning it");
        assert_eq!((id.as_str(), stage), ("corner-lot", Stage::Planning));
        let (_, stage, status) = press("Make an offer");
        assert_eq!(stage, Stage::Selection, "{status}");
        press("Pause");
        press("Your projects");
        let (id, stage, _) = press("Deep Creek Village");
        assert_eq!((id.as_str(), stage), ("deep-creek", Stage::Building));
        // The corner lot gets as far as its loan by itself, then time stops for the player.
        h.state_mut().running = true;
        for _ in 0..500 {
            if !h.state().running {
                break;
            }
            h.state_mut().step_once();
        }
        assert!(h.state().status.starts_with("Deep Creek Corner: "), "{}", h.state().status);
        h.run_steps(3);
        h.get_by_label("Your projects").click();
        h.run_steps(3);
        h.get_by_label("Sign the loan");
        let real = h.state();
        assert_eq!(real.holding.imbalance(&real.village), 0);
    }
}
