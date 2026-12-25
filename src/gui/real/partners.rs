//! Local partners on the panels: what each one brings and wants, and the new owners they find.

use bevy_egui::egui::{self, RichText};
use life_towers::business_name;
use life_towers::evolve::describe;
use life_towers::site::partners::Promise;
use life_towers::site::venture::Refusal;
use life_towers::site::{Deal, Stage, Who, usd};

use super::super::office::{in_words, years};
use super::super::theme;
use super::dock::{GREEN, RED, WARN, main};
use super::screens::{explain, grey, meter, money, note, title};
use super::Real;

/// Days before a date from which the player is reminded on screen.
const SOON: u32 = 180;

/// "the Small Business Center" at the start of a line.
fn capital(name: &str) -> String {
    let mut c = name.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

fn count(n: u32, one: &str, many: &str) -> String {
    if n == 1 { format!("one {one}") } else { format!("{n} {many}") }
}

impl Real {
    /// Promises that are due before long and not done yet.
    pub fn due_soon(&self) -> usize {
        let v = &self.village.venture;
        v.unkept().filter(|p| p.due.is_some_and(|d| d.saturating_sub(v.day) <= SOON)).count()
    }

    fn brings(&self, who: Who) -> String {
        let v = &self.village.venture;
        let p = &v.site.partners;
        match who {
            Who::Office => format!("a grant of {} {}", money(v.grant_offer()), if v.stage == Stage::Open { "now" } else { "on opening day" }),
            Who::Center => "people who want to open a shop, with some training".to_owned(),
            Who::Lender => format!("loans of {} to new owners who are short of savings", money(usd(p.lender.loan * v.rent_level()))),
            Who::Street => format!("{:.0}% more customers while there is a market", 100.0 * p.street.custom),
            Who::College => format!("trained staff, who get {:.0}% more done while it teaches here", 100.0 * p.college.skill),
        }
    }

    fn wants(&self, who: Who) -> String {
        let v = &self.village.venture;
        let (p, n) = (&v.site.partners, v.wanted(who));
        match who {
            Who::Office => format!("{n} jobs in your shops. If there are fewer than {:.0} by then, you pay part of the grant back", (p.office.enough * n as f64).ceil()),
            Who::Center => format!("{}: {:.0}% less rent for {}, and you pay for fitting out the shop", count(n, "starter lease", "starter leases"), 100.0 * p.center.rent_cut, years(p.center.lease)),
            Who::Lender => format!("{} of {} for people it lends to", count(n, "lease", "leases"), years(p.lender.lease)),
            Who::Street => format!("{} of weekly markets at {} a year, and local shops first", if n == 1 { "a year".to_owned() } else { format!("{n} years") }, money(usd(v.site.more.market))),
            Who::College => format!("an empty shop for {}, free of rent", years(p.college.lends)),
        }
    }

    /// Everybody who could help, and what has been promised to whom.
    pub fn partners(&mut self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        if v.plan.buildings == 0 || v.stage >= Stage::Sold {
            return;
        }
        ui.heading("Local partners");
        explain(ui, "Each brings something and wants a promise kept by a date. Break one and all of them trust you less. New tenants hear about it too: they pay less rent and come more slowly, in every project in this city.");
        if v.bad_name() > 0.005 {
            ui.label(RichText::new(format!("Your name has suffered here. New tenants pay up to {:.0}% less rent, and shops fill {:.0}% more slowly. It mends with time, and faster when you keep promises.", 100.0 * v.rent_lost(), 100.0 * (1.0 - v.haste()))).color(WARN));
        }
        let mut said = None;
        let mut classes = false;
        // Promises come first.
        let mut all = Who::ALL.to_vec();
        all.sort_by_key(|&w| v.promise(w).is_none());
        for who in all {
            ui.separator();
            let trust = v.partners.trust[who as usize];
            title(ui, &capital(who.name(&v.site.partners)));
            if let Some(p) = v.promise(who) {
                self.promised(ui, p);
                if who == Who::College && p.due.is_some() && p.done == 0 {
                    classes = ui.button("Lend them an empty shop").on_hover_text("The smallest empty shop. Nobody else can rent it meanwhile.").clicked();
                }
                continue;
            }
            // There is one grant to a project.
            if who == Who::Office && v.can_promise(who) == Err(Refusal::Already) {
                grey(ui, if v.partners.last[0] == Some(true) { "You kept your promise, and the grant is yours." } else { "There is no second grant for this project." });
                continue;
            }
            ui.label(format!("Brings {}.", self.brings(who)));
            ui.label(format!("Wants {}.", self.wants(who)));
            let from = if v.stage == Stage::Open { "from today" } else { "from opening day" };
            grey(ui, format!("You have {} {from}. Trust: {trust:.0} of 100.", years(v.time_for(who))));
            let can = v.can_promise(who);
            let b = ui.add_enabled(can.is_ok(), egui::Button::new(format!("Promise {}", ["the jobs", "starter leases", "long leases", "markets", "a classroom"][who as usize])));
            if let Err(no) = &can {
                note(ui, format!("Not now: {no}."));
            }
            if b.clicked() {
                said = Some(who);
            }
        }
        if let Some(who) = said {
            let r = self.village.venture.make_promise(who);
            self.act(r, false);
        }
        if classes {
            self.status = match self.village.hold_classes() {
                Ok(()) => "The college has begun to teach in one of your shops.".to_owned(),
                Err(e) => format!("Not done: {e}."),
            };
        }
    }

    /// How far a promise has got, and when it is due.
    fn promised(&self, ui: &mut egui::Ui, p: &Promise) {
        let v = &self.village.venture;
        let n = v.wanted(p.who);
        ui.label(format!("You promised {}.", self.wants(p.who)));
        let Some(due) = p.due else {
            grey(ui, format!("You have {} from opening day.", years(v.time_for(p.who))));
            return;
        };
        let left = due.saturating_sub(v.day);
        let share = p.done as f64 / n.max(1) as f64;
        meter(ui, share.min(1.0), if share >= 1.0 { GREEN } else if left <= SOON { RED } else { theme::WARNING }, format!("{} of {n}", p.done));
        let when = format!("Due {}, in {left} days.", v.date_on(due));
        if left <= SOON && share < 1.0 {
            ui.label(RichText::new(when).color(WARN));
        } else {
            grey(ui, when);
        }
    }

    /// The people a partner has found for an empty shop, and the deals to offer them.
    pub fn introduced(&mut self, ui: &mut egui::Ui) {
        let Some(o) = &self.village.owners else { return };
        let (g, v) = (&self.village, &self.village.venture);
        title(ui, &format!("New owners for {}", self.shop_name(o.shop)));
        note(ui, format!("{} knows them. They wait {} more days, and the shop is kept for them.", capital(&v.site.partners.center.name), o.until.saturating_sub(v.day)));
        let (p, mut deal, mut loan) = (&v.site.partners, self.deal, self.lend);
        let still = |w: Who| v.promise(w).filter(|p| p.due.is_some() && p.done < p.need).map_or(String::new(), |p| format!(" ({} of {} promised)", p.done, p.need));
        ui.radio_value(&mut deal, Deal::Usual, "The rent they offer");
        ui.radio_value(&mut deal, Deal::Starter, format!("Starter lease{}", still(Who::Center))).on_hover_text(format!("{:.0}% less rent for {}, and you pay for fitting out the shop. It gives them the best chance.", 100.0 * p.center.rent_cut, years(p.center.lease)));
        ui.radio_value(&mut deal, Deal::Share, "Share of sales").on_hover_text(format!("{:.0}% less rent, but you get {:.0}% of what they sell above their own plan.", 100.0 * p.center.share_cut, 100.0 * p.center.share));
        let lends = v.helps(Who::Lender) && deal != Deal::Starter;
        loan &= lends;
        if v.helps(Who::Lender) {
            ui.add_enabled(lends, egui::Checkbox::new(&mut loan, format!("With a loan{}", still(Who::Lender)))).on_hover_text(format!("{} lends them money, and wants a lease of {}.", capital(&p.lender.name), years(p.lender.lease))).on_disabled_hover_text("The lender wants a longer lease than a starter lease.");
        }
        let mut said = None;
        let w = &g.world;
        for a in &o.people {
            let b = g.with_deal(a, deal, loan);
            let name = business_name(a.uid, a.sector);
            ui.separator();
            title(ui, &name);
            let per = |m| g.per_foot(m, w.bays_of(o.shop));
            let free = if b.terms.free_days > 0 { format!(", first {} days free", b.terms.free_days) } else { String::new() };
            ui.label(format!("{}. ${:.0} per sq ft for {}{free}. The going rent is ${:.0}.", a.sector.name(), per(b.terms.rent), years(b.terms.days), per(w.going_rent(o.shop))));
            let stays = w.prospects(&b);
            meter(ui, stays, if stays >= 0.8 { GREEN } else { theme::WARNING }, format!("{:.0}% still here in a year", 100.0 * stays));
            let ways = describe(&a.traits);
            note(ui, format!("{}. Savings for {:.0} days without a sale.", if ways.is_empty() { "Ordinary in every way".to_owned() } else { in_words(&ways) }, b.savings_days));
            let bill = if deal == Deal::Starter { g.fitting_out(a) } else { 0 };
            let text = if bill > 0 { format!("Rent it to them and pay {}", money(bill)) } else { "Rent it to them".to_owned() };
            if ui.add(main(&text)).clicked() {
                said = Some(a.uid);
            }
        }
        ui.separator();
        let no = ui.button("Pick none of them").clicked();
        (self.deal, self.lend) = (deal, loan);
        if let Some(uid) = said {
            self.status = match self.village.take_in(uid, deal, loan) {
                Ok(name) => format!("{name} has signed the lease."),
                Err(e) => format!("Not done: {e}."),
            };
        } else if no {
            self.village.turn_down();
            self.status = "The shop can be let to others again.".to_owned();
        }
        ui.add_space(8.0);
    }

    /// What selling today would do to promises that have not been kept.
    pub fn broken_by_sale(&self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        let names: Vec<&str> = v.unkept().map(|p| p.who.name(&v.site.partners)).collect();
        if names.is_empty() {
            return;
        }
        ui.label(RichText::new(format!("You would break your promise to {}.", names.join(", "))).color(WARN));
        if v.grant_at_risk() > 0 {
            grey(ui, format!("{} of the city's grant is paid back out of the sale.", money(v.grant_at_risk())));
        }
    }
}

/// Something to point at in a list.
pub fn waiting(n: usize) -> String {
    if n == 1 { "A new owner is waiting".to_owned() } else { format!("{n} new owners are waiting") }
}
