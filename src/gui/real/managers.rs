//! Who looks after a place once it is open: the player, or somebody who is paid for it.

use bevy_egui::egui::{self, RichText};
use life_towers::site::dollars;

use super::super::theme::thousands;
use super::Real;
use super::dock::WARN;
use super::screens::{explain, title};
use super::work::tidy;

impl Real {
    /// Say so if the player looks after more places than they have time for.
    pub fn too_many(&self) -> Option<String> {
        let (yours, time) = (self.holding.yours(&self.village), self.site.managers.yourself);
        if self.holding.busy(&self.village) <= time as f64 {
            return None;
        }
        Some(if self.holding.jobs.time() == 0.0 {
            format!("You look after {yours} places with shops and have time for {time}. Pay a manager for one of them: see Tenants.")
        } else {
            format!("Your places and jobs take more time than you have: {} of {time}. Pay a manager for a place, or somebody to run a job.", tidy(self.holding.busy(&self.village)))
        })
    }

    /// Choose who does the daily work here.
    pub fn managers(&mut self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        if !v.has_work() {
            return;
        }
        title(ui, "Who looks after this place");
        let (m, rent, mut who) = (&v.site.managers, v.rent_a_month(), v.manager);
        // To the nearest hundred dollars, because the rent changes every day.
        let part = |share: f64| format!("${} a month", thousands(100.0 * (dollars(rent) * share / 100.0).round()));
        let fee = |share: f64| format!("{:.0}% of rent, {}", 100.0 * share, part(share));
        ui.radio_value(&mut who, None, "You do").on_hover_text(format!("You have time for {} places with shops. Your own company gets {}, and you keep part of that.", m.yourself, fee(v.site.player.management_fee)));
        for (k, p) in m.people.iter().enumerate() {
            let quick = if p.skill > 0.6 { "Seldom misses a promise" } else { "Cheap, but slow to answer, and can miss a promise" };
            let fills = if p.haste > 1.0 { format!(", and shops fill {:.0}% faster", 100.0 * (p.haste - 1.0)) } else { String::new() };
            ui.radio_value(&mut who, Some(k), format!("{}: {}", p.name, fee(p.fee))).on_hover_text(format!("{quick}{fills}."));
        }
        if v.wasted() > 0.0 {
            let what = if self.holding.jobs.time() > 0.0 { "places and jobs" } else { "places" };
            ui.label(RichText::new(format!("You look after {} {what} and have time for {}. This one wastes {} of rent, and the neighbors see the mess.", tidy(self.holding.busy(&self.village)), m.yourself, part(v.wasted()))).color(WARN));
        }
        explain(ui, "A manager picks the tenants and does what you promised local partners. Loans, building and selling stay with you.");
        if who != v.manager {
            let r = self.village.hire(who);
            self.act(r, false);
        }
        ui.add_space(4.0);
    }
}
