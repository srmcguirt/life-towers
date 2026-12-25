//! The list of the player's projects: which one is on screen, which one needs them, and what
//! else they could buy.

use bevy_egui::egui::{self, RichText};
use life_towers::site::venture::{Account, Venture};
use life_towers::site::{Plan, Site, Stage, usd};
use life_towers::world::Money;

use std::sync::Arc;

use super::dock::{RED, Tab, WARN, card};
use super::screens::{explain, grey, money, title};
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

/// The plan people start from, or on a lot from the city map all that fits.
pub fn most(site: &Site) -> Plan {
    if site.lot.is_some() { Plan { buildings: 3, townhomes: u32::MAX, ..Plan::default() } } else { Plan::default() }.sensible(site)
}

/// About what the player has to bring for a plot, on top of the bank's and the investors' money.
pub fn your_part(site: &Site) -> Money {
    let p = &site.pursuit;
    let owners = most(site).budget(site).to_fund() as f64 * (1.0 - site.loan.to_cost);
    (site.player.share * (owners + usd(p.bid + p.diligence + p.rezoning) as f64)) as Money
}

impl Real {
    /// Nothing is left to run once every project has been sold or lost.
    pub fn over(&self) -> bool {
        self.holding.projects(&self.village).iter().all(|v| v.venture.stage >= Stage::Sold)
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
            });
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
        let mut buy = None;
        let map = ui.button("Find an empty lot on the city map").clicked();
        for site in self.holding.offers(&self.village) {
            egui::CollapsingHeader::new(format!("For sale: {}", site.address.split(',').next().unwrap_or(&site.name))).id_salt(&site.id).show(ui, |ui| {
                ui.label(&site.story);
                let cost = Plan::default().sensible(&site).budget(&site).total();
                grey(ui, format!("The whole project costs about {}. You bring about {}, and the bank and investors bring the rest.", money(cost), money(your_part(&site))));
                explain(ui, "It gets its own company and its own loan. If it fails, your other projects are safe.");
                if ui.button("Start planning it").clicked() {
                    buy = Some(site.clone());
                }
            });
        }
        if let Some(number) = go.filter(|&n| n != self.village.number) {
            self.holding.go(&mut self.village, number);
            self.arrive();
        }
        if let Some(site) = buy {
            self.buy(site);
        }
        if map {
            (self.town.open, self.listing) = (true, false);
        }
    }

    /// Begin a project on this land, and look at it.
    pub fn buy(&mut self, site: Site) {
        let plan = most(&site);
        self.holding.start(&mut self.village, site);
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
        self.status = match v.news.last() {
            None => format!("This is {} today. Choose a plan, then make an offer.", v.site.address),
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
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), Real::new(Options { seed: Some(5), until: Some("building".into()), ..Default::default() }));
        h.run_steps(3);
        let mut press = |label: &str| {
            // A name can also stand in a heading, so look among the buttons only.
            h.get_by(|n| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.contains(label))).click();
            h.run_steps(8);
            (h.state().site.id.clone(), h.state().village.venture.stage, h.state().status.clone())
        };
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
