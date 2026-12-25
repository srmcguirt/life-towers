//! The panels: what the player plans, what the city and the neighbors make of it, and where
//! the money is.

use bevy_egui::egui::{self, Color32, RichText, Sense, vec2};
use egui_plot::{HoverPosition, Line, Plot, PlotPoints};
use life_towers::history::decimal_year;
use life_towers::site::layout;
use life_towers::evolve::describe;
use life_towers::site::venture::{Account, Month, Refusal};
use life_towers::site::{Plan, Stage, Work, dollars, usd};
use life_towers::world::Money;
use life_towers::{Answer, Sector, business_name};

use super::super::office::{in_words, years};
use super::super::theme;
use super::dock::{BAR, GREEN, GREY, INK, LIME, RED, Tab, WARN, head, main, months, tick};
use super::menus::Page;
use super::settings::Names;
use super::{Eye, Layer, Real, kit, projects};

pub const SPEEDS: [(&str, f32); 4] = [("1 day", 1.0), ("1 week", 7.0), ("1 month", 30.0), ("3 months", 91.0)];

pub fn money(m: Money) -> String {
    let d = dollars(m);
    let sign = if d < -0.5 { "-" } else { "" };
    let a = d.abs();
    if a >= 1e6 { format!("{sign}${:.2}M", a / 1e6) } else if a >= 1e4 { format!("{sign}${:.0}k", a / 1e3) } else { format!("{sign}${a:.0}") }
}

pub fn grey(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).color(GREY));
}

pub fn note(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).color(GREY).small());
}

/// Say whether the player wants the notes that only explain.
pub fn show_notes(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("notes"), on));
}

/// Something that only explains. Players who know how it works can turn these off.
pub fn explain(ui: &mut egui::Ui, text: impl Into<String>) {
    if ui.data(|d| d.get_temp(egui::Id::new("notes"))).unwrap_or(true) {
        note(ui, text);
    }
}

pub fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(egui::FontId::new(19.0, head())));
}

/// Names on the left, figures on the right.
pub fn table<K: Into<String>>(ui: &mut egui::Ui, id: &str, rows: impl IntoIterator<Item = (K, String)>) {
    egui::Grid::new(id).num_columns(2).spacing([10.0, 2.0]).show(ui, |ui| {
        for (k, value) in rows {
            grey(ui, k);
            ui.label(value);
            ui.end_row();
        }
    });
}

fn wait(days: Option<u32>, from: u32) -> String {
    match days {
        Some(d) if d <= from => "done".to_owned(),
        Some(d) => format!("{:.1} years from now", (d - from) as f32 / 365.0),
        None => "not within 25 years".to_owned(),
    }
}

/// A share as a bar with its figure beside it.
pub fn meter(ui: &mut egui::Ui, share: f64, color: Color32, text: String) {
    ui.horizontal(|ui| {
        let (r, painter) = ui.allocate_painter(vec2(170.0, 14.0), Sense::hover());
        let bar = r.rect.shrink2(vec2(0.0, 2.0));
        painter.rect_filled(bar, 3.0, BAR);
        painter.rect_filled(bar.with_max_x(bar.left() + bar.width() * share.clamp(0.0, 1.0) as f32), 3.0, color);
        painter.rect_stroke(bar, 3.0, egui::Stroke::new(1.5, INK), egui::StrokeKind::Middle);
        ui.label(text);
    });
}

impl Real {
    pub fn act(&mut self, result: Result<(), Refusal>, go: bool) {
        match result {
            Ok(()) => {
                self.running |= go;
                if let Some((_, text)) = self.village.venture.news.last() {
                    self.status = text.clone();
                }
            }
            Err(e) => self.status = format!("Not done: {e}."),
        }
    }

    /// What the project is waiting for, and the buttons that move it on.
    pub fn next_step(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            let v = &self.village.venture;
            let stage = v.stage;
            ui.heading(projects::stage_name(v, stage));
            if v.trouble.is_some() {
                self.trouble(ui);
            }
            let v = &self.village.venture;
            match stage {
                Stage::Planning => {
                    ui.label(&self.site.story);
                    let fee = money(usd(self.site.pursuit.bid));
                    let send = if self.site.land.ready {
                        grey(ui, format!("The seller asks {} for the land. You pay it when the loan is signed.", money(usd(self.site.land.price))));
                        format!("Make an offer, {fee} for lawyers")
                    } else {
                        ui.label(format!("Chance that the city picks this proposal: {:.0}%", 100.0 * v.selection_odds()));
                        format!("Send the proposal for {fee}")
                    };
                    if ui.add(main(&send)).clicked() {
                        let r = self.village.venture.submit();
                        self.act(r, true);
                    }
                }
                Stage::Selection | Stage::Diligence | Stage::Design | Stage::Closing | Stage::Clearing => {
                    let what = match stage {
                        Stage::Selection if self.site.land.ready => "Lawyers are writing the contract for the land.",
                        Stage::Selection => "The city is comparing proposals. Everything you spend now is lost if it picks somebody else.",
                        Stage::Diligence if self.site.land.old_floor_area > 0.0 => "Engineers test the soil and look for asbestos, and lawyers check who owns what.",
                        Stage::Diligence => "Engineers test the soil, and lawyers check who owns what.",
                        Stage::Design => "Architects draw the plans and the city checks them.",
                        Stage::Closing => "Lawyers for you, the investors and the bank are agreeing the loan.",
                        _ => "Machines are getting the site ready.",
                    };
                    explain(ui, what);
                    grey(ui, format!("{} days to go", v.left));
                }
                Stage::Rezoning => {
                    explain(ui, "Most of the land is zoned for houses only. The council has to vote on your plan, and listens to the neighbors.");
                    ui.label(format!("Chance of a yes: {:.0}%", 100.0 * v.vote_odds()));
                    grey(ui, format!("The vote is in {} days", v.left));
                }
                Stage::Refused => {
                    ui.label("Change the plan so that it suits the neighbors and the city better, then apply again. The same plan has to wait a year.");
                    ui.label(format!("Chance of a yes with this plan: {:.0}%", 100.0 * v.vote_odds()));
                    if ui.add(main("Apply again")).clicked() {
                        let r = self.village.venture.submit();
                        self.act(r, true);
                    }
                }
                Stage::Ready => {
                    let offer = v.loan_offer();
                    ui.label(format!("The bank offers up to {} at {:.2}%, and the rate moves with the economy. You put in another {}, and your investors {}.", money(offer), 100.0 * v.building_rate(), money(v.still_to_pay()), {
                        money((v.equity() - v.you.paid_in - v.investors.paid_in - v.still_to_pay()).max(0))
                    }));
                    let cost = dollars(v.budget.to_fund());
                    let most = 100.0 * dollars(offer) / cost;
                    let [mut borrow, mut aside, mut bring] = [(100.0 * v.borrow_share).min(most), 100.0 * v.reserve_share, 100.0 * v.share()];
                    let (least, all) = (100.0 * v.asked, 100.0 * v.site.player.most);
                    egui::Grid::new("loan").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        grey(ui, "Borrow, share of cost");
                        if ui.add(egui::Slider::new(&mut borrow, 40.0..=most).step_by(1.0).suffix("%").fixed_decimals(0)).on_hover_text("A smaller loan is easier to replace if the economy turns, but ties up more of your own cash.").changed() {
                            let _ = self.village.venture.borrow_at_most(if borrow > most - 0.5 { 1.0 } else { borrow / 100.0 });
                        }
                        ui.end_row();
                        grey(ui, "Put aside for bad times");
                        if ui.add(egui::Slider::new(&mut aside, 0.0..=10.0).step_by(1.0).suffix("%").fixed_decimals(0)).on_hover_text("Cash in the project's account, paid in by you and your investors on signing. It pays bills when rents cannot.").changed() {
                            let _ = self.village.venture.set_reserve(aside / 100.0);
                        }
                        ui.end_row();
                        grey(ui, "Your part of the rest");
                        if ui.add(egui::Slider::new(&mut bring, least..=all).step_by(1.0).suffix("%").fixed_decimals(0)).on_hover_text(format!("Your part of what the bank does not lend. Investors ask for at least {least:.0}% and pay what is left. Bring more and you own more of the project, but more of your own cash is at stake.")).changed() {
                            let _ = self.village.venture.bring(bring / 100.0);
                        }
                        ui.end_row();
                    });
                    let v = &self.village.venture;
                    if v.plan.buildings > 0 {
                        grey(ui, format!("{:.0}% of the shops have signed up. Waiting for more of them gets a bigger loan, but costs time.", 100.0 * v.prelet));
                    }
                    ui.horizontal(|ui| {
                        if ui.add(main("Sign the loan and build")).clicked() {
                            let r = self.village.venture.close_loan();
                            self.act(r, true);
                        }
                        if ui.button("Wait").clicked() {
                            self.running = true;
                        }
                    });
                }
                Stage::Building => {
                    meter(ui, v.progress(), theme::SERIES_A, format!("{:.0}% built", 100.0 * v.progress()));
                    grey(ui, format!("{} days to go, {} days of delays so far.{}", v.build_days - v.build_done, v.overrun_days, if v.plan.buildings > 0 { format!(" {:.0}% of the shops have signed up.", 100.0 * v.prelet) } else { String::new() }));
                    if v.plan.buildings == 0 {
                        return;
                    }
                    let can = !v.early_plaza && v.progress() >= 0.3;
                    if ui.add_enabled(can, egui::Button::new(format!("Open the plaza early: {}", money(usd(self.site.pursuit.early_plaza))))).on_hover_text("Markets and music while the rest is being built. The neighbors get something for their patience.").clicked() {
                        let r = self.village.venture.open_plaza_early();
                        self.act(r, false);
                    }
                }
                Stage::Open if self.just_opened() => {
                    let v = &self.village.venture;
                    ui.label(format!("You have nothing to pay today. The building loan of {} is due by {}, and until then rent and home sales have time to grow.", money(v.debt()), v.date_on(v.next_due().unwrap_or(v.day))));
                    explain(ui, "Shops and homes fill over the coming months. Once they earn enough, a long-term loan pays off this one. The game tells you when it is ready.");
                    if ui.add(main("Start filling the village")).clicked() {
                        self.running = true;
                    }
                }
                Stage::Open => {}
                Stage::Sold if v.sale == Some(0) => {
                    ui.label(format!("All {} homes are sold. You put in {} and got back {}, besides your fees.", v.plan.townhomes, money(v.you.paid_in), money(v.you.received)));
                }
                Stage::Sold => {
                    ui.label(format!("Sold for {}. You put in {} and got back {}, besides your fees.", money(v.sale.unwrap_or(0)), money(v.you.paid_in), money(v.you.received)));
                }
                Stage::Lost => {
                    ui.label(format!("The bank owns this project now. Your holding company still has {}. If that covers your part, you can build somewhere else.", money(v.balance(Account::Holding))));
                    if ui.add(main("Find another site")).clicked() {
                        self.listing = true;
                    }
                    if ui.button("Start a new game").clicked() {
                        self.go_to(Page::Place);
                    }
                }
            }
            if stage <= Stage::Building && self.tab != Some(Tab::Neighbors) && ui.button("Win over the neighbors").clicked() {
                self.open_tab(Tab::Neighbors);
            }
        });
    }

    /// What the village earns and owes, and the long-term loan that takes over from the bank's
    /// building loans.
    pub fn money_tab(&mut self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        if v.stage == Stage::Open {
            let (shops, flats) = v.income();
            let gap = v.monthly_gap();
            table(ui, "income", [("Rent from shops", format!("{} a year", money(usd(shops)))), ("Rent from flats", format!("{} a year", money(usd(flats)))), ("Worth today", money(v.value())), ("Owed to the bank", money(v.debt()))]);
            if v.debt() > 0 {
                let cost = if v.loan.permanent { 12.0 * dollars(v.loan.payment) } else { dollars(v.loan.owed) * v.loan.rate };
                let cost = cost + if v.addition.is_some() { 0.0 } else { dollars(v.works.owed) * v.works.rate };
                let times = (shops + flats) / cost.max(1.0);
                let color = if times >= 1.25 { GREEN } else if times >= 1.0 { theme::WARNING } else { RED };
                meter(ui, times / 2.0, color, format!("rent is {times:.1} times the loan's cost"));
            }
            if gap > 0 {
                ui.label(RichText::new(format!("Rent falls short by {} a month. There is {} put aside or still promised by you and your investors.", money(gap), money(v.reserve + v.still_promised()))).color(WARN));
            }
            if v.loan.owed > 0 && !v.loan.permanent {
                ui.label(format!("The building loan of {} is due by {}.", money(v.loan.owed), v.date_on(v.loan.due)));
            }
            if let Some(a) = &v.addition {
                ui.label(format!("The new building has its own loan: {} of {} used. Owners are paid nothing until it is paid off.", money(v.works.owed), money(v.works.limit)));
                grey(ui, format!("Ready in {}.", months(a.days_left())));
            } else if v.works.owed > 0 {
                ui.label(format!("The loan for the new building, {}, is due by {}. Owners are paid nothing until it is gone.", money(v.works.owed), v.date_on(v.works.due)));
            }
            if v.can_refinance() {
                let (short, offer) = (v.short_of_new_loan(), v.permanent_offer());
                if short > 0 && v.trouble.is_none() {
                    title(ui, "Nothing to pay yet");
                    ui.label("When the project earns enough, a long-term loan pays off the building loan. More rent brings it closer, and so does every home you sell.");
                    meter(ui, offer as f64 / (offer + short) as f64, theme::SERIES_A, format!("a bank would lend {} of the {} it takes", money(offer), money(offer + short)));
                    if self.loan_due_soon() {
                        ui.label(RichText::new("The loan is due soon. If the project does not earn enough by then, the bank may give it one more year, or ask you for the rest. You can still fill empty shops, lower the home prices or sell the project.").color(WARN));
                    }
                } else {
                    ui.label(format!("A bank would lend {} for the long term on today's income.", money(offer)));
                }
                if v.trouble.is_none() && ui.add_enabled(short == 0, main("Take a long-term loan")).on_disabled_hover_text("Not yet. Keep the game running while the shops and homes fill.").on_hover_text("Pays off the building loan at a lower rate. Anything left over goes to the owners.").clicked() {
                    let r = self.village.venture.refinance();
                    self.act(r, true);
                }
            }
            ui.add_space(8.0);
        }
        let v = &self.village.venture;
        title(ui, "You and the project");
        table(ui, "you", [("You have put in", money(v.you.paid_in)), ("You have got back", money(v.you.received)), ("Put aside for bad times", money(v.reserve))]);
        ui.add_space(8.0);
        self.companies(ui);
    }

    /// Is it opening day, with a loan that worries the player more than it should?
    pub fn just_opened(&self) -> bool {
        let v = &self.village.venture;
        v.stage == Stage::Open && v.opened == Some(v.day) && v.next_due().is_some()
    }

    /// Does a building loan run out within half a year, with nothing yet to take its place?
    pub fn loan_due_soon(&self) -> bool {
        let v = &self.village.venture;
        v.can_refinance() && v.short_of_new_loan() > 0 && v.next_due().is_some_and(|d| d < v.day + 180)
    }

    /// Selling the whole village, which asks twice.
    fn sell_it(&mut self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        let left = v.sale_proceeds();
        if !self.sure {
            let sell = ui.add_enabled(left >= 0, egui::Button::new(format!("Sell this project for about {}", money(v.value()))));
            if sell.on_disabled_hover_text(format!("That would not cover its debts: {} is missing.", money(-left))).clicked() {
                self.sure = true;
            }
        } else {
            ui.label(format!("The owners would share {} after the loan and costs. There is no way back.", money(left)));
            self.broken_by_sale(ui);
            ui.horizontal(|ui| {
                if ui.button("Sell it").clicked() {
                    let r = self.village.sell();
                    self.act(r, false);
                    (self.sure, self.running) = (false, false);
                }
                if ui.button("Keep it").clicked() {
                    self.sure = false;
                }
            });
        }
    }

    /// The project owes money it does not have: how much, to whom, until when, and the ways out.
    fn trouble(&mut self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        let Some(t) = v.trouble else { return };
        let (mine, theirs) = v.rescue_cost();
        ui.label(RichText::new(format!("In trouble: the bank takes over in {} days", t.until.saturating_sub(v.day))).color(RED).strong());
        ui.label(if t.loan_due {
            format!("The loan of {} is due. A bank would lend {} today, which leaves you {} short.", money(v.debt()), money(v.permanent_offer()), money(v.short_of_new_loan()))
        } else {
            format!("Bills of {} are late, and you and your investors have put in all you promised.{}", money(v.behind()), if v.stage == Stage::Building { " The builders have stopped work." } else { "" })
        });
        let (can, wait, worth) = (v.balance(Account::Holding) >= mine, v.bank_would_wait(), v.value());
        let put = ui.add_enabled(can, main(&format!("Put in {}", money(mine))));
        let put = put.on_disabled_hover_text(format!("Your holding company only has {}.", money(v.balance(Account::Holding))));
        grey(ui, if theirs > 0 { format!("Your investors would add {}. You can lose this too.", money(theirs)) } else { "Your investors will not add anything: the project is worth less than it owes.".to_owned() });
        let ask = ui.add_enabled(wait, egui::Button::new("Ask the bank for a year"));
        grey(ui, if v.eased() { "The bank has already given you time once.".to_owned() } else if wait { "It agrees, because waiting beats selling now. Interest you cannot pay is added to the loan.".to_owned() } else { format!("It refuses: the project is worth {} and owes {}.", money(worth), money(v.debt())) });
        let broke = !can && !wait;
        if v.stage == Stage::Open {
            let (sell, homes) = (v.addition.is_none() && v.sale_proceeds() >= 0, v.homes_sold < v.plan.townhomes as f64);
            if sell {
                self.sell_it(ui);
                grey(ui, "A sale pays off the bank, and the owners share the rest.");
            }
            if homes {
                self.home_prices(ui);
                grey(ui, "Every home you sell makes the loan smaller.");
            }
            if t.loan_due {
                grey(ui, "You can also keep the game running. If rent and home sales make up the difference in time, a long-term loan takes over by itself.");
            } else if broke && !sell {
                grey(ui, "You can also keep the game running. If enough rent comes in before the time is up, the bills get paid.");
            }
        }
        let give = ui.button("Give it to the bank").on_hover_text("You lose what you put in. Your holding company keeps the rest of its money.");
        ui.separator();
        if put.clicked() {
            let r = self.village.venture.rescue();
            self.act(r, true);
        } else if ask.clicked() {
            let r = self.village.venture.ask_for_time();
            self.act(r, true);
        } else if give.clicked() {
            let r = self.village.give_up();
            self.act(r, false);
        }
    }

    pub fn neighbors_tab(&mut self, ui: &mut egui::Ui) {
        self.support(ui);
        ui.add_space(6.0);
        let stage = self.village.venture.stage;
        if stage <= Stage::Building && ui.button(format!("Hold a community meeting: {}", money(usd(self.site.pursuit.meeting)))).on_hover_text("Listening to people wins support. The first meetings do the most.").clicked() {
            let r = self.village.venture.meet();
            self.act(r, false);
        }
        if stage == Stage::Open && ui.button("Plant trees or hold a market").clicked() {
            self.open_tab(Tab::Outdoors);
        }
        ui.add_space(6.0);
        self.partners(ui);
    }

    fn support(&self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        let color = if v.support >= 55.0 { GREEN } else if v.support >= 40.0 { theme::WARNING } else { RED };
        let word = if v.support >= 65.0 { "behind you" } else if v.support >= 50.0 { "mostly for it" } else if v.support >= 38.0 { "divided" } else { "against it" };
        meter(ui, v.support / 100.0, color, format!("{:.0}, {word}", v.support));
        let plan = if v.stage <= Stage::Ready { self.plan } else { v.plan };
        let mut why = vec![
            (if plan.keep_school { "keeping the old school" } else { "tearing the old school down" }, if self.site.school.floor_area == 0.0 { 0.0 } else if plan.keep_school { 14.0 } else { -8.0 }),
            ("open space", 24.0 * (plan.open_space(self.site) - 0.5).clamp(-0.4, 0.4)),
            (if plan.local_first { "local shops first" } else { "chains first" }, plan.local_shops()),
        ];
        let homes = -(0.3 * (plan.homes(self.site) as f64 - 45.0)).max(0.0);
        let asks = -3.0 * (plan.free_land as i32 + plan.city_park as i32) as f64;
        why.extend([("many homes", homes), ("asking the city for money", asks), ("what you did since", v.goodwill), ("local partners", v.voice())]);
        why.retain(|w| w.1.abs() >= 0.5);
        note(ui, format!("Out of 50: {}.", why.iter().map(|(what, by)| format!("{what} {by:+.0}")).collect::<Vec<_>>().join(", ")));
        explain(ui, "It sways the council's vote, how fast homes sell and how many customers the shops get.");
    }

    fn planning(&self) -> bool {
        self.village.venture.stage <= Stage::Ready
    }

    /// What the plan adds up to, under each part of it.
    fn whole_plan(&mut self, ui: &mut egui::Ui) {
        let s = self.site;
        self.plan = self.plan.sensible(s);
        let plan = self.plan;
        ui.separator();
        title(ui, "The whole plan");
        if !s.land.ready {
            meter(ui, plan.fit(s) / 100.0, theme::SERIES_A, format!("{:.0}, fits the city's plan", plan.fit(s)));
        }
        table(ui, "whole", [("Cost", money(self.outlook.cost)), ("Shops and offices", format!("{} sq ft", theme::thousands(plan.floor_space(s)))), ("Homes", plan.homes(s).to_string()), ("Parking spaces", format!("{:.0}", plan.stalls(s))), ("Stays open", format!("{:.0}% of {:.1} acres", 100.0 * plan.open_space(s), s.land.acres))]);
        if self.village.venture.stage >= Stage::Design && plan != self.village.venture.plan {
            ui.label(RichText::new("The council approved a different plan. Going back on it costs support.").color(WARN));
            ui.horizontal(|ui| {
                if ui.button("Change it").clicked() {
                    let r = self.village.venture.revise(plan);
                    self.act(r, false);
                }
                if ui.button("Leave it as approved").clicked() {
                    self.plan = self.village.venture.plan;
                }
            });
        } else {
            let _ = self.village.venture.revise(plan);
        }
    }

    /// Between the loan and opening day, and once the village is sold, there is nothing to choose.
    fn not_now(&self, ui: &mut egui::Ui) {
        grey(ui, if self.village.venture.stage < Stage::Open { "The builders keep to the plan you signed for. You can build more once this place is open." } else { "This place belongs to somebody else now." });
    }

    pub fn shops_tab(&mut self, ui: &mut egui::Ui) {
        if self.site.shops.most == 0 {
            return grey(ui, "This lot is meant for homes, so there are no shops here.");
        }
        if self.planning() {
            let (s, p) = (self.site, &mut self.plan);
            if s.school.floor_area > 0.0 {
                ui.radio_value(&mut p.keep_school, false, "Clear the site and build new");
                ui.radio_value(&mut p.keep_school, true, "Restore the main school building").on_hover_text("It becomes the market hall, with shops below and offices above. State and federal tax credits for old buildings pay for part of it.");
            }
            ui.horizontal(|ui| {
                grey(ui, "Buildings with shops");
                let most = p.most_buildings(s);
                if most > 1 {
                    ui.add(egui::Slider::new(&mut p.buildings, 1..=most));
                } else {
                    ui.label("1, there is no room for more");
                }
            });
            if s.flats.per_building > 0 {
                ui.checkbox(&mut p.flats, "Flats above the new shops");
            }
            ui.checkbox(&mut p.local_first, "Local businesses first").on_hover_text("Popular, but they take longer to sign up than chains.");
            return self.whole_plan(ui);
        }
        if self.village.venture.stage != Stage::Open {
            return self.not_now(ui);
        }
        self.why_not(ui);
        let plan = self.village.venture.plan;
        if plan.most_buildings(self.site) <= plan.buildings {
            return grey(ui, "There is no room left for another building.");
        }
        ui.horizontal_top(|ui| {
            self.offer(ui, "Shops with flats above", plan.with_building(true));
            ui.separator();
            self.offer(ui, "Shops only", plan.with_building(false));
        });
    }

    pub fn homes_tab(&mut self, ui: &mut egui::Ui) {
        if self.site.townhomes.most == 0 {
            return grey(ui, if self.site.lot.is_some() { "This lot is meant for shops, so there are no homes here." } else { "This lot is too small for homes." });
        }
        if self.planning() {
            let (s, p) = (self.site, &mut self.plan);
            // One notch for each row. The last row is shorter.
            let (row, most) = (s.townhomes.row, s.townhomes.most);
            let mut rows = p.townhomes.div_ceil(row);
            ui.horizontal(|ui| {
                grey(ui, "Townhomes to sell");
                let least = (s.shops.most == 0) as u32;
                ui.add(egui::Slider::new(&mut rows, least..=most.div_ceil(row)).custom_formatter(|n, _| (n as u32 * row).min(most).to_string()).custom_parser(|t| t.parse::<f64>().ok().map(|n| (n / row as f64).ceil())));
            });
            p.townhomes = (rows * row).min(most);
            explain(ui, "Selling homes pays down the building loan. Too many of them worry the neighbors.");
            return self.whole_plan(ui);
        }
        if self.village.venture.stage != Stage::Open {
            return self.not_now(ui);
        }
        self.why_not(ui);
        ui.horizontal_top(|ui| {
            self.offer(ui, "Another row of homes", self.village.venture.plan.with_row(self.site));
            ui.separator();
            ui.vertical(|ui| {
                title(ui, "Homes for sale");
                self.home_prices(ui);
            });
        });
    }

    fn home_prices(&mut self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        let mut cut = v.home_cut;
        if v.plan.townhomes == 0 {
            grey(ui, "There are none here.");
        } else {
            grey(ui, format!("{:.0} of {} townhomes sold", v.homes_sold.floor(), v.plan.townhomes));
            if v.homes_sold < v.plan.townhomes as f64 {
                grey(ui, format!("The next ones go for {} each.", money(usd(v.home_price()))));
                ui.horizontal(|ui| {
                    grey(ui, "Home prices:");
                    for (name, c) in [("full", 0.0), ("5% off", 0.05), ("10% off", 0.10), ("15% off", 0.15)] {
                        ui.selectable_value(&mut cut, c, name).on_hover_text("Lower prices sell homes faster, and every sale pays down the building loan.");
                    }
                });
            }
        }
        self.village.venture.cut_home_price(cut);
    }

    pub fn outdoors_tab(&mut self, ui: &mut egui::Ui) {
        if self.planning() {
            if self.site.land.ready {
                grey(ui, "There is a small patio in front. After opening day you can plant trees and hold a market.");
                return self.whole_plan(ui);
            }
            let p = &mut self.plan;
            ui.checkbox(&mut p.city_park, "Ask the city to pay for the plaza and park");
            ui.checkbox(&mut p.free_land, "Ask the city for the land for $1");
            explain(ui, "Asking the city for money costs support. Fewer buildings and homes leave more open space.");
            return self.whole_plan(ui);
        }
        if self.village.venture.stage != Stage::Open {
            return self.not_now(ui);
        }
        let v = &self.village.venture;
        let m = &self.site.more;
        let mut done = None;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(320.0);
                title(ui, "Trees and benches");
                grey(ui, "Shade along the sidewalks, for good.");
                table(ui, "trees", [("Cost", money(usd(m.trees))), ("You put in", money(v.own_part(usd(m.trees)))), ("Neighbors", format!("{:+.0}", m.trees_support))]);
                if ui.add_enabled(!v.trees, main(if v.trees { "Planted" } else { "Plant them" })).clicked() {
                    done = Some(true);
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                let on = v.day < v.market;
                title(ui, "Weekly market");
                grey(ui, "On the plaza, every week for a year.");
                table(ui, "market", [("Cost", money(usd(m.market))), ("You put in", money(v.own_part(usd(m.market)))), ("Neighbors", format!("{:+.0} while it runs", m.market_support))]);
                if ui.add_enabled(!on, main(&if on { format!("Runs for {}", months(v.market - v.day)) } else { "Hold it".to_owned() })).clicked() {
                    done = Some(false);
                }
            });
        });
        if let Some(trees) = done {
            let v = &mut self.village.venture;
            let r = if trees { v.plant_trees() } else { v.hold_market() };
            self.act(r, false);
        }
    }

    /// Why nothing more can be built today, if it is the same for everything.
    fn why_not(&self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        if let Some(a) = &v.addition {
            ui.label(format!("The builders are here for another {}. One thing at a time.", months(a.days_left())));
        } else if let Err(e @ Refusal::FirstLoan) = v.can_add(v.plan.with_building(false)).and(v.can_add(v.plan.with_row(self.site))) {
            ui.label(RichText::new(format!("Before you can build more, {e}. See Money.")).color(WARN));
        }
    }

    /// Something that could be built now: what it costs, what it brings, and the button to try
    /// it on the map.
    fn offer(&mut self, ui: &mut egui::Ui, name: &str, plan: Plan) {
        ui.vertical(|ui| {
            ui.set_width(320.0);
            title(ui, name);
            let v = &self.village.venture;
            let can = v.can_add(plan);
            if can == Err(Refusal::NoRoom) || plan == v.plan {
                grey(ui, "There is no room left on the site.");
                return;
            }
            let q = v.quote(plan);
            let homes = plan.townhomes - v.plan.townhomes;
            let brings = if homes > 0 { ("Sells for", format!("about {} for {homes} homes", money(q.sales))) } else { ("Brings in", format!("{} a year when full", money(q.rent))) };
            table(ui, name, [("Costs", money(q.cost)), ("You put in", money(q.you)), ("Bank lends up to", money(q.loan)), brings, ("Ready in", months(q.days))]);
            if ui.add_enabled(can.is_ok(), main("Place it")).on_disabled_hover_text(can.map_or_else(|e| format!("Not yet: {e}."), |()| String::new())).clicked() {
                self.try_out(plan);
            }
        });
    }

    /// Empty shops, and what can be done to them.
    pub fn improve_tab(&mut self, ui: &mut egui::Ui) {
        if self.village.venture.stage != Stage::Open {
            grey(ui, "Fit out, renovate, join or split empty shops here once this place is open.");
            return;
        }
        let w = &self.village.world;
        let empty: Vec<usize> = self.village.shops().into_iter().filter(|&v| w.business_at(v).is_none()).collect();
        if empty.is_empty() {
            grey(ui, "Every shop is let. Work can only be done while a shop is empty.");
            return;
        }
        let shop = self.shop.filter(|s| empty.contains(s)).unwrap_or(empty[0]);
        self.shop = Some(shop);
        for &v in &empty {
            let name = self.shop_name(v);
            ui.selectable_value(&mut self.shop, Some(v), name);
        }
        ui.separator();
        let going = self.village.per_foot(w.going_rent(shop), w.bays_of(shop));
        let mut rows = vec![("State of the shop", format!("{:.0}%", 100.0 * w.property.condition[shop])), ("Going rent", format!("${going:.0} per sq ft"))];
        if let life_towers::property::Fit::For(s) = w.property.fit[shop] {
            rows.insert(0, ("Fitted out for", s.name().to_owned()));
        }
        table(ui, "shop", rows);
        let mut go = None;
        let mut button = |ui: &mut egui::Ui, name: String, work: Work, tip: &str| {
            let cost = self.village.improve_cost(shop, work).map(|c| self.village.to_dollars(c));
            let text = cost.map_or(name.clone(), |c| format!("{name}: {}", money(c)));
            if ui.add_enabled(cost.is_some(), egui::Button::new(text)).on_hover_text(tip).on_disabled_hover_text("Nothing to gain here.").clicked() {
                go = Some(work);
            }
        };
        button(ui, "Renovate".into(), Work::Renovate, "A shop in good shape earns more rent.");
        button(ui, "Join with the next shop".into(), Work::Join, "One larger shop. The one next to it has to be empty too.");
        button(ui, "Split in two".into(), Work::Split, "Smaller shops are easier to let.");
        ui.add_space(4.0);
        title(ui, "Fit it out for");
        egui::Grid::new("fit").num_columns(2).spacing([6.0, 6.0]).show(ui, |ui| {
            for (k, s) in Sector::ALL.into_iter().enumerate() {
                button(ui, s.name().to_owned(), Work::Fit(s), "Kitchens, counters or clean rooms draw the trades that need them, and they pay more.");
                if k % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        note(ui, "The project pays. You and your investors add what it is short of.");
        if let Some(work) = go {
            self.status = match self.village.improve(shop, work) {
                Ok(()) => "The work is done and the shop is ready to let.".to_owned(),
                Err(e) => format!("Not done: {e}."),
            };
        }
    }

    /// Which shop this is, in words.
    pub fn shop_name(&self, shop: usize) -> String {
        let (b, f, x) = self.village.world.coords(shop);
        let floor = if f > 0 { ", upstairs" } else { "" };
        if b == 0 && self.village.venture.plan.keep_school { format!("School{floor}, unit {}", x + 1) } else { format!("Building {}{floor}, unit {}", b + 1, x + 1) }
    }

    // ---- the tenants ----------------------------------------------------------

    pub fn tenants_tab(&mut self, ui: &mut egui::Ui) {
        if self.village.venture.opened.is_none() {
            grey(ui, format!("Your tenants will be listed here. {:.0}% of the shops have signed up before opening day.", 100.0 * self.village.venture.prelet));
            return;
        }
        let p = self.village.world.portfolio();
        if p.suites == 0 {
            grey(ui, "The shops belong to somebody else now.");
            return;
        }
        meter(ui, p.let_suites as f64 / p.suites as f64, GREEN, format!("{} of {} units let", p.let_suites, p.suites));
        self.introduced(ui);
        self.managers(ui);
        let agent = &mut self.village.world.letting_agent;
        if self.village.venture.managed().is_none() {
            ui.radio_value(agent, true, "A letting agent picks the tenants").on_hover_text("Takes the best bet for each shop, renews at fair rents, and charges a fee for every new tenant.");
            ui.radio_value(agent, false, "I pick them myself").on_hover_text("The game stops when somebody applies.");
        }
        if !*agent {
            self.renewals(ui);
            self.applicants(ui);
        }
        ui.add_space(4.0);
        title(ui, "Your tenants");
        if self.layer == Some(Layer::Rent) {
            ui.horizontal_wrapped(|ui| self.rent_key(ui));
        }
        let w = &self.village.world;
        egui::Grid::new("tenants").num_columns(3).min_col_width(10.0).spacing([8.0, 3.0]).show(ui, |ui| {
            for v in self.village.shops() {
                let (r, painter) = ui.allocate_painter(vec2(14.0, 14.0), Sense::hover());
                let color = self.rent_color(v);
                painter.rect(r.rect.shrink(1.0), 0.0, color, egui::Stroke::new(1.5, INK), egui::StrokeKind::Inside);
                if let Some(i) = w.business_at(v) {
                    let k = w.pop.sector[i];
                    ui.label(business_name(w.pop.uid[i], k)).on_hover_text(format!("{}. {}", k.name(), self.shop_name(v)));
                    grey(ui, format!("${:.0} per sq ft", self.village.per_foot(w.pop.lease[i].rent, w.bays_of(v))));
                } else if self.village.classroom() == Some(v) {
                    ui.label("College classes").on_hover_text(self.shop_name(v));
                    grey(ui, "free");
                } else {
                    ui.label(RichText::new("Empty").color(RED)).on_hover_text(self.shop_name(v));
                    grey(ui, "");
                }
                ui.end_row();
            }
        });
        if p.let_suites < p.suites && ui.button("Improve an empty shop").clicked() {
            self.open_tab(Tab::Improve);
        }
    }

    /// Tenants whose leases are running out, and what they offer to stay.
    fn renewals(&mut self, ui: &mut egui::Ui) {
        let mut said = None;
        for r in self.village.world.renewals.clone().iter().filter(|r| r.answer == Answer::Pending) {
            let w = &mut self.village.world;
            let Some(i) = w.firm_by_uid(r.uid) else { continue };
            let (v, name) = (r.office as usize, business_name(r.uid, w.pop.sector[i]));
            let (going, bays, now) = (w.going_rent(v), w.bays_of(v), w.pop.lease[i].rent);
            let [offer, now, usual] = [r.terms.rent, now, going].map(|m| self.village.per_foot(m, bays));
            ui.separator();
            ui.strong(format!("{name} wants to stay"));
            ui.label(format!("Offers ${offer:.0} per sq ft for {}. Pays ${now:.0} now. The going rent is ${usual:.0}.", years(r.terms.days)));
            let w = &mut self.village.world;
            ui.horizontal(|ui| {
                if ui.button("Agree").clicked() {
                    said = Some(w.accept_renewal(r.uid).map(|()| format!("{name} will stay.")));
                }
                if ui.add_enabled(going > r.terms.rent, egui::Button::new("Ask the going rent")).on_hover_text("They agree, or they leave when the lease is up.").clicked() {
                    said = Some(w.counter_renewal(r.uid, going).map(|ok| if ok { format!("{name} will stay at the going rent.") } else { format!("{name} will leave when the lease is up.") }));
                }
                if ui.button("Let them go").clicked() {
                    said = Some(w.refuse_renewal(r.uid).map(|()| format!("{name} will leave when the lease is up.")));
                }
            });
            explain(ui, "Without an answer they stay from month to month.");
        }
        if let Some(r) = said {
            self.status = r.unwrap_or_else(|e| format!("Not done: {e}."));
        }
    }

    /// Everybody who wants a shop: what they offer, and how likely they are to last.
    fn applicants(&mut self, ui: &mut egui::Ui) {
        let mut list = self.village.world.applicants.clone();
        let w = &self.village.world;
        list.sort_by(|a, b| a.office.cmp(&b.office).then(w.applicant_score(b).total_cmp(&w.applicant_score(a))).then(a.uid.cmp(&b.uid)));
        if list.is_empty() && self.village.world.portfolio().let_suites < self.village.world.portfolio().suites {
            grey(ui, "Nobody is asking for the empty shops yet. Run the game: it stops when somebody does.");
        }
        let mut said = None;
        for (k, a) in list.iter().enumerate() {
            let w = &self.village.world;
            let name = business_name(a.uid, a.sector);
            let v = a.office as usize;
            let first = k == 0 || list[k - 1].office != a.office;
            let rivals = list.get(k + 1).is_some_and(|b| b.office == a.office);
            ui.separator();
            if first {
                grey(ui, self.shop_name(v));
            }
            ui.horizontal(|ui| {
                ui.strong(&name);
                if first && rivals {
                    ui.label(RichText::new(" best bet ").background_color(LIME)).on_hover_text("The most rent over the lease, weighed by the chance that they are still here to pay it.");
                }
            });
            let [rent, going] = [a.terms.rent, w.going_rent(v)].map(|m| self.village.per_foot(m, w.bays_of(v)));
            let free = if a.terms.free_days > 0 { format!(", first {} days free", a.terms.free_days) } else { String::new() };
            ui.label(format!("{}. ${rent:.0} per sq ft for {}{free}. The going rent is ${going:.0}.", a.sector.name(), years(a.terms.days)));
            let stays = w.prospects(a);
            meter(ui, stays, if stays >= 0.8 { GREEN } else { theme::WARNING }, format!("{:.0}% still here in a year", 100.0 * stays));
            let ways = describe(&a.traits);
            note(ui, format!("{}. Savings for {:.0} days without a sale.", if ways.is_empty() { "Ordinary in every way".to_owned() } else { in_words(&ways) }, a.savings_days));
            let w = &mut self.village.world;
            ui.horizontal(|ui| {
                if ui.button("Accept").clicked() {
                    said = Some(w.accept(a.uid).map(|()| format!("{name} has signed for {}.", years(a.terms.days))));
                }
                if ui.add_enabled(!a.haggled, egui::Button::new("Ask 10% more")).on_hover_text("They agree, or they walk away.").on_disabled_hover_text("They have already come up once.").clicked() {
                    said = Some(w.haggle(a.uid).map(|ok| if ok { format!("{name} agreed to pay more.") } else { format!("{name} walked away.") }));
                }
                if ui.button("Decline").clicked() {
                    said = Some(w.decline(a.uid).map(|()| format!("You turned {name} down.")));
                }
            });
        }
        if let Some(r) = said {
            self.status = r.unwrap_or_else(|e| format!("Not done: {e}."));
        }
    }

    /// Every stage from the first drawing to the first sale, and where the project is.
    fn road(&self, ui: &mut egui::Ui) {
        title(ui, "The road to opening day");
        let v = &self.village.venture;
        let now = if v.stage == Stage::Refused { Stage::Rezoning } else { v.stage };
        for s in [Stage::Planning, Stage::Selection, Stage::Diligence, Stage::Rezoning, Stage::Design, Stage::Ready, Stage::Clearing, Stage::Building, Stage::Open] {
            if s == Stage::Rezoning && self.site.land.ready {
                continue;
            }
            let here = s == now || (s == Stage::Ready && now == Stage::Closing);
            if s < now && !here {
                tick(ui, true, projects::stage_name(v, s).to_owned());
                continue;
            }
            ui.horizontal(|ui| {
                let (r, p) = ui.allocate_painter(vec2(20.0, 20.0), Sense::hover());
                p.circle(r.rect.center(), 8.5, if here { LIME } else { Color32::WHITE }, egui::Stroke::new(2.0, INK));
                ui.label(RichText::new(projects::stage_name(v, s)).color(if here { INK } else { GREY }));
            });
        }
    }

    // ---- right: the money ---------------------------------------------------

    /// How it could end, how it has gone so far, and the way out.
    pub fn results_tab(&mut self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        let ended = v.stage >= Stage::Sold;
        if v.stage == Stage::Open {
            self.sell_it(ui);
            ui.add_space(8.0);
        }
        let (v, o) = (&self.village.venture, &self.outlook);
        if !ended {
            title(ui, "If all goes to plan");
            note(ui, "Every vote won, no surprises, sold ten years after opening. This is what you would show investors. Real projects seldom go this smoothly.");
            let yearly = |r: Option<f64>| r.map_or("none".to_owned(), |r| format!("{:.1}% a year", 100.0 * r));
            table(ui, "outlook", [
                ("Cost of the project", money(o.cost)),
                ("Worth when finished", money(o.worth)),
                ("First rent", wait(o.first_rent, v.day)),
                ("First payment to owners", wait(o.first_payout, v.day)),
                ("All money back", wait(o.money_back, v.day)),
                ("You put in", money(o.player_in)),
                ("You end up ahead by", money(o.player_out - o.player_in)),
                ("Your return", yearly(o.player_return)),
                ("Your investors' return", yearly(o.investor_return)),
            ]);
            if o.worth < o.cost {
                ui.label(RichText::new("It would be worth less than it costs. Only grants, tax credits and fees make this work.").color(WARN));
            }
            if o.opened.is_none() {
                ui.label(RichText::new("Your holding company cannot pay its share of this plan. Borrow more, put less aside or build less.").color(RED));
            }
            if o.lost {
                ui.label(RichText::new("Even if all goes well, this plan cannot pay off its loan.").color(RED));
            }
            ui.add_space(8.0);
            self.bad_times(ui);
        }
        ui.add_space(8.0);
        self.chart(ui);
        ui.add_space(8.0);
        let v = &self.village.venture;
        title(ui, "What it costs");
        let b = if v.stage <= Stage::Ready { self.plan.budget(self.site) } else { v.budget };
        egui::Grid::new("budget").num_columns(2).spacing([10.0, 1.0]).show(ui, |ui| {
            for (name, m) in b.lines().into_iter().filter(|l| l.1 > 0) {
                grey(ui, name);
                ui.label(money(m));
                ui.end_row();
            }
            ui.strong("Total");
            ui.strong(money(b.total()));
            ui.end_row();
            for (name, m) in [("Paid by tax credits", b.credits), ("Paid by the city", b.city)] {
                if m > 0 {
                    grey(ui, name);
                    ui.label(money(-m));
                    ui.end_row();
                }
            }
        });
        note(ui, "Prices are estimates from published regional figures, not quotes. The settings file names the source of each.");
        ui.add_space(8.0);
        if self.village.venture.stage < Stage::Open {
            self.road(ui);
            ui.add_space(8.0);
        }
        title(ui, "What happened");
        let v = &self.village.venture;
        for (day, text) in v.news.iter().rev().take(14) {
            note(ui, format!("{}: {text}", v.date_on(*day)));
        }
    }

    /// The same plan in a hundred slumps.
    fn bad_times(&self, ui: &mut egui::Ui) {
        let o = &self.slump;
        title(ui, "If a slump like 2008 hits");
        let when = if self.village.venture.stage < Stage::Building { "around the building work" } else { "in the coming year" };
        explain(ui, format!("A hundred tries at a slump that begins {when}, some milder than 2008 and some worse. You ask the bank for time and put in more money while you can."));
        let color = if o.lost >= 15 { RED } else if o.lost >= 4 { theme::WARNING } else { GREEN };
        meter(ui, o.lost as f64 / 100.0, color, format!("the bank takes it {} times in 100", o.lost));
        table(ui, "slump", [
            ("You have to add money", format!("{} times in 100", o.added)),
            ("You usually end up with", format!("{}{}", if o.typical > 0 { "+" } else { "" }, money(o.typical))),
            ("In the worst ten", format!("{}{} or less", if o.bad > 0 { "+" } else { "" }, money(o.bad))),
        ]);
        if o.lost >= 4 && self.village.venture.stage <= Stage::Ready {
            explain(ui, "Borrowing less and putting cash aside before you sign lowers the danger.");
        }
    }

    fn chart(&self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        title(ui, "Your money, in and out, since the start");
        let lines = [("So far", theme::SERIES_A), ("If all goes to plan", Color32::from_gray(0x8c))];
        ui.horizontal(|ui| {
            for (name, color) in lines {
                let (r, p) = ui.allocate_painter(vec2(14.0, 12.0), Sense::hover());
                p.line_segment([r.rect.left_center(), r.rect.right_center()], egui::Stroke::new(3.0, color));
                note(ui, name);
            }
        });
        let points = |months: &[Month]| -> PlotPoints<'static> { months.iter().map(|m| [decimal_year(self.site.start.0, (v.begun + m.day) as u64), dollars(m.player)]).collect() };
        Plot::new("money").height(170.0).allow_drag(false).allow_zoom(false).allow_scroll(false).allow_boxed_zoom(false).allow_double_click_reset(false).include_y(0.0).show_grid([false, true]).y_axis_min_width(44.0)
            .x_axis_formatter(|mark, _| if mark.value.fract().abs() < 1e-6 { format!("{:.0}", mark.value) } else { String::new() })
            .y_axis_formatter(|mark, _| money(usd(mark.value)))
            .label_formatter(|hover| match hover {
                HoverPosition::NearDataPoint { plot_name, position, .. } => Some(format!("{plot_name}\n{:.0}\n{}", position.x.floor(), money(usd(position.y)))),
                HoverPosition::Elsewhere { .. } => None,
            })
            .show(ui, |p| {
                if v.stage < Stage::Sold {
                    p.line(Line::new(lines[1].0, points(&self.outlook.months)).color(lines[1].1).width(2.0));
                }
                p.line(Line::new(lines[0].0, points(&v.months)).color(lines[0].1).width(2.0));
            });
        explain(ui, "It dips for years before it rises: first your own money, then the bank's, then tenants, and only then you.");
    }

    fn companies(&self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        title(ui, "Your companies");
        let line = |ui: &mut egui::Ui, depth: f32, name: &str, cash: Money, tip: &str| {
            ui.horizontal(|ui| {
                ui.add_space(depth * 16.0);
                ui.label(name);
                grey(ui, money(cash));
            })
            .response
            .on_hover_text(tip);
        };
        line(ui, 0.0, self.company(), v.balance(Account::Holding), "Owns the others. Lenders to a project cannot reach it.");
        line(ui, 1.0, "Development company", v.balance(Account::Development), "Earns a fee for getting the project built. More than half of it goes to staff.");
        line(ui, 1.0, "Management company", v.balance(Account::Management), if v.managed().is_some() { "Earns nothing here while a manager looks after the place." } else { "Earns a share of the rents for running the place." });
        line(ui, 1.0, &format!("{} LLC", self.site.name), v.balance(Account::Project), "Owns the land and the buildings and owes the bank. If it fails, only it fails.");
        ui.horizontal(|ui| {
            ui.add_space(32.0);
            let joined = v.stage >= Stage::Design && v.stage != Stage::Lost;
            note(ui, if v.investors.paid_in > 0 { format!("owned {:.0}% by you, {:.0}% by investors who put in {}", 100.0 * v.owned(), 100.0 - 100.0 * v.owned(), money(v.investors.paid_in)) } else if joined { "your investors are in, but have not paid yet".to_owned() } else { "all yours until investors join after the vote".to_owned() });
        });
        explain(ui, format!("Money the project pays out goes in this order: {:.0}% a year on everyone's capital, then the capital itself, then {:.0}% of the rest to you for running it and the remainder by share.", 100.0 * self.site.player.preferred, 100.0 * self.site.player.promote));
    }

    // ---- the picture ----------------------------------------------------------

    pub fn view(&mut self, ui: &mut egui::Ui, area: egui::Rect) {
        let r = ui.interact(area, ui.id().with("view"), Sense::click_and_drag());
        let (shift, scroll, pinch) = ui.input(|i| (i.modifiers.shift, i.smooth_scroll_delta.y, i.zoom_delta()));
        if r.dragged() {
            let orbit = r.dragged_by(egui::PointerButton::Secondary) || shift;
            self.goal.drag(r.drag_delta(), orbit, self.screen.y);
            if let Some(land) = &self.land {
                self.goal.stand_on(land);
            }
            let up = self.eye.focus.y;
            self.eye = Eye { far: self.eye.far, ..self.goal };
            self.eye.focus.y = up;
        }
        if r.hovered() {
            let far = self.goal.far;
            self.goal.zoom(scroll + 400.0 * (pinch - 1.0));
            if far != self.goal.far && let Some(land) = &self.land {
                self.goal.stand_on(land);
            }
        }
        if self.settings.names != Names::Never {
            self.signs(ui, area);
        }
        if self.tour.is_none() {
            self.over_the_scene(ui);
        }
    }

    /// Names over the real places nearby, and over the village's own shops.
    fn signs(&self, ui: &egui::Ui, area: egui::Rect) {
        let painter = ui.painter_at(area);
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let mut taken: Vec<egui::Rect> = Vec::new();
        let mut put = |at: bevy::math::Vec3, text: &str, reach: f32, color: Color32| {
            let Some((p, far)) = self.eye.project(at, self.screen) else { return };
            let pointed = || pointer.is_some_and(|q| q.distance(p) < 80.0);
            if far > reach || !area.contains(p) || self.settings.names == Names::Pointed && !pointed() {
                return;
            }
            let g = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(13.0), INK);
            let r = egui::Rect::from_center_size(p, g.size() + vec2(16.0, 6.0));
            let covered = [r.left_center(), r.right_center()].iter().any(|&q| ui.ctx().layer_id_at(q).is_some_and(|l| l.order != egui::Order::Background));
            if covered || !area.contains_rect(r) || taken.iter().any(|t| t.intersects(r)) {
                return;
            }
            painter.rect_filled(r, 2.0, Color32::WHITE);
            painter.rect_filled(egui::Rect::from_min_size(r.min, vec2(5.0, r.height())), 2.0, color);
            painter.rect_stroke(r, 2.0, egui::Stroke::new(1.5, INK), egui::StrokeKind::Outside);
            painter.galley(r.min + vec2(10.0, 3.0), g, INK);
            taken.push(r);
        };
        let v = &self.village.venture;
        if v.opened.is_some() {
            let plan = v.plan;
            let ground = plan.layout(self.site);
            let mut k = 0;
            let all = Real::tenants(&self.village);
            for b in 0..plan.buildings as usize {
                for f in 0..plan.letting_floors(b as u32) as usize {
                    let l = ground.shops[b];
                    // Signs hang on the side that can be seen.
                    let from = self.eye.transform().translation;
                    let front = l.point(0.0, 1.0);
                    let facing = (from.x - l.at[0]) * (front[0] - l.at[0]) + (-from.z - l.at[1]) * (front[1] - l.at[1]);
                    let side = l.deep / 2.0 * facing.signum();
                    let mut last = String::new();
                    for x in 0..8 {
                        if let Some((s, name)) = &all[k]
                            && *name != last
                        {
                            put(kit::at(l.point((x as f32 + 0.5) * l.long / 8.0 - l.long / 2.0, side), 4.6 + 5.4 * f as f32), name, 210.0, theme::SECTOR_COLORS[s.idx()]);
                            last = name.clone();
                        }
                        k += 1;
                    }
                }
            }
        }
        if self.tour.is_some() {
            // Nothing here belongs to the player.
        } else if v.stage < Stage::Clearing && !self.preview && self.site.school.floor_area > 0.0 {
            put(kit::at(layout::SCHOOL.at, 19.0), "Old Deep Creek school", 900.0, theme::MINE);
        } else if self.eye.far > 170.0 {
            put(kit::at(self.look(&self.village).plan.layout(self.site).plaza.at, 22.0), &self.site.name, 1600.0, theme::MINE);
        }
        for other in self.holding.projects(&self.village).into_iter().map(|v| &v.venture)
            .filter(|o| o.site.id != self.site.id && o.site.lot.is_none() && self.site.lot.is_none())
        {
            put(kit::at(other.plan.layout(other.site).shops[0].at, 16.0), &other.site.name, 1600.0, theme::MINE);
        }
        if let Some(lot) = &self.site.lot {
            for (name, line) in lot.streets.iter().filter(|s| !s.0.is_empty()) {
                put(kit::at(line[line.len() / 2], 1.5), name, 1000.0, theme::OTHER);
            }
            for p in self.land.iter().flat_map(|l| &l.map.places) {
                put(kit::at(p.at, 9.0), &p.name, 700.0, theme::OTHER);
            }
            return;
        }
        for (name, p) in &self.places {
            put(kit::at(*p, self.tour.as_ref().map_or(0.0, |t| t.ground) + 11.0), name, 1000.0, theme::OTHER);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Options;
    use super::*;
    use egui_kittest::Harness;
    use life_towers::site::Who;
    use egui_kittest::kittest::Queryable;

    fn window(options: Options) -> Harness<'static, Real> {
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), Real::new(options));
        h.run_steps(3);
        h
    }

    /// Click what carries exactly this label, or else the only thing whose label contains it.
    fn press(h: &mut Harness<'static, Real>, label: &str) {
        match h.query_by_label(label) {
            Some(b) => b.click(),
            None => h.get_by_label_contains(label).click(),
        }
        h.run_steps(3);
    }

    /// Deal with unpaid bills the way a player would, from the red box on the left.
    fn way_out(h: &mut Harness<'static, Real>) {
        if h.state().village.venture.trouble.is_none() {
            return;
        }
        h.run_steps(3);
        h.get_by_label_contains("In trouble");
        press(h, if h.state().village.venture.bank_would_wait() { "Ask the bank for a year" } else { "Put in $" });
        h.state_mut().running = false;
        assert!(h.state().village.venture.stage != Stage::Lost, "{}", h.state().status);
    }

    #[test]
    fn an_unanswered_bill_can_be_met_from_the_red_box() {
        let kept = life_towers::site::Plan { keep_school: true, ..Default::default() };
        let mut h = window(Options { seed: Some(2), until: Some("trouble".into()), plan: Some(kept), ..Default::default() });
        assert!(h.state().village.venture.trouble.is_some(), "{}", h.state().status);
        press(&mut h, "Put in $");
        let v = &h.state().village.venture;
        assert!(v.trouble.is_none() && v.rescued > 0, "{:?} {:?} {:?} rescued {} day {} news {:?}", v.stage, v.trouble, v.rescue_cost(), v.rescued, v.day, v.news.iter().rev().take(3).collect::<Vec<_>>());
        let mut h = window(Options { seed: Some(2), until: Some("trouble".into()), plan: Some(kept), ..Default::default() });
        press(&mut h, "Give it to the bank");
        assert_eq!(h.state().village.venture.stage, Stage::Lost);
        assert_eq!(h.state().village.world.portfolio().suites, 0);
        h.run_steps(3);
    }

    /// Every game reaches this day owing far more than the player has, which is no reason to stop.
    #[test]
    fn opening_day_says_that_nothing_has_to_be_paid_yet() {
        let mut h = window(Options { seed: Some(3), until: Some("building".into()), ..Default::default() });
        while h.state().village.venture.stage == Stage::Building {
            if h.state().village.venture.trouble.is_some() {
                way_out(&mut h);
            }
            h.state_mut().step_once();
        }
        h.run_steps(3);
        let v = &h.state().village.venture;
        assert!(v.stage == Stage::Open && !h.state().running, "{:?}", v.stage);
        assert!(v.short_of_new_loan() > v.balance(Account::Holding));
        h.get_by_label_contains("You have nothing to pay today");
        press(&mut h, "Money");
        h.get_by_label_contains("Nothing to pay yet");
        press(&mut h, "Start filling the village");
        assert!(h.state().running);
        h.state_mut().running = false;
        h.state_mut().step_once();
        h.run_steps(3);
        assert!(h.query_by_label_contains("You have nothing to pay today").is_none());
    }

    /// The loan is due in a slump, the bank will not wait and the player cannot pay.
    #[test]
    fn a_player_who_cannot_pay_still_has_somewhere_to_go() {
        let mut h = window(Options { seed: Some(516), until: Some("trouble".into()), ..Default::default() });
        let v = &h.state().village.venture;
        assert!(v.stage == Stage::Open && v.trouble.is_some_and(|t| t.loan_due), "{}", h.state().status);
        assert!(!v.bank_would_wait() && v.rescue_cost().0 > v.balance(Account::Holding), "the hard case");
        press(&mut h, "15% off");
        assert_eq!(h.state().village.venture.home_cut, 0.15);
        for _ in 0..100 {
            h.state_mut().step_once();
        }
        assert_eq!(h.state().village.venture.stage, Stage::Lost);
        h.run_steps(3);
        press(&mut h, "Start a new game");
        assert_eq!(h.state().menus.page, Some(Page::Place));
        h.state_mut().menus.page = None;
        h.run_steps(3);
        press(&mut h, "Find another site");
        press(&mut h, "For sale");
        press(&mut h, "Start planning it");
        assert_eq!(h.state().village.venture.stage, Stage::Planning);
        assert!(!h.state().over());
    }

    #[test]
    fn a_project_in_trouble_can_be_sold_from_the_red_box() {
        let mut h = window(Options { seed: Some(501), until: Some("trouble".into()), ..Default::default() });
        let v = &h.state().village.venture;
        assert!(v.stage == Stage::Open && v.trouble.is_some() && v.sale_proceeds() >= 0, "{}", h.state().status);
        press(&mut h, "Sell this project");
        press(&mut h, "Sell it");
        assert_eq!(h.state().village.venture.stage, Stage::Sold);
        assert_eq!(h.state().village.venture.imbalance(), 0);
    }

    #[test]
    fn the_city_map_opens_and_shows_every_layer() {
        let mut h = window(Options { seed: Some(3), ..Default::default() });
        assert!(h.query_by_label_contains("The city today").is_none());
        press(&mut h, "City");
        press(&mut h, "City map");
        h.get_by_label_contains("The city today");
        for layer in ["Jobs", "Roads", "Services", "People"] {
            h.get_all_by_label(layer).next().unwrap().click();
            h.run_steps(3);
        }
        h.get_by_label_contains("The neighborhood around your site");
    }

    /// From the old school to a sale, with nothing but the buttons.
    #[test]
    fn a_player_can_build_and_sell_the_village_from_the_panels() {
        let mut h = window(Options { seed: Some(3), ..Default::default() });
        press(&mut h, "Restore the main school building");
        press(&mut h, "Neighbors");
        assert!(h.state().village.venture.plan.keep_school);
        for _ in 0..3 {
            press(&mut h, "Hold a community meeting");
        }
        assert_eq!(h.state().village.venture.meetings, 3);
        for _ in 0..20 * 365 {
            if matches!(h.state().village.venture.stage, Stage::Planning | Stage::Refused | Stage::Ready) {
                h.run_steps(2);
            }
            match h.state().village.venture.stage {
                Stage::Planning => press(&mut h, "Send the proposal"),
                Stage::Refused => press(&mut h, "Apply again"),
                Stage::Ready => press(&mut h, "Sign the loan and build"),
                Stage::Open => break,
                _ => {}
            }
            h.state_mut().running = false;
            h.state_mut().step_once();
            way_out(&mut h);
        }
        assert_eq!(h.state().village.venture.stage, Stage::Open, "{}", h.state().status);
        h.run_steps(3);
        press(&mut h, "Homes");
        press(&mut h, "10% off");
        assert_eq!(h.state().village.venture.home_cut, 0.10);
        for _ in 0..330 {
            h.state_mut().step_once();
            way_out(&mut h);
        }
        press(&mut h, "Tenants");
        assert!(h.get_all_by_label_contains("per sq ft").count() > 5, "the tenants are listed");
        for _ in 0..2 * 365 {
            if h.state().village.venture.short_of_new_loan() == 0 || h.state().village.venture.loan.permanent {
                break;
            }
            h.state_mut().step_once();
            way_out(&mut h);
        }
        h.run_steps(3);
        if !h.state().village.venture.loan.permanent {
            press(&mut h, "Money");
            press(&mut h, "Take a long-term loan");
        }
        assert!(h.state().village.venture.loan.permanent, "{}", h.state().status);
        press(&mut h, "Results");
        press(&mut h, "Sell this project");
        assert_eq!(h.state().village.venture.stage, Stage::Open, "it asks first");
        press(&mut h, "Sell it");
        assert_eq!(h.state().village.venture.stage, Stage::Sold);
    }

    #[test]
    fn a_promise_can_be_made_and_a_new_owner_taken_in() {
        let mut h = window(Options { seed: Some(3), until: Some("building".into()), ..Default::default() });
        press(&mut h, "Neighbors");
        press(&mut h, "Promise starter leases");
        assert!(h.state().village.venture.promise(Who::Center).is_some(), "{}", h.state().status);
        h.get_by_label_contains("You promised");
        for _ in 0..5 * 365 {
            h.state_mut().step_once();
            way_out(&mut h);
            if h.state().village.owners.is_some() {
                break;
            }
        }
        h.run_steps(3);
        // The game says so, and the note leads to the people.
        h.get_by(|n| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.contains("waiting"))).click();
        h.run_steps(3);
        press(&mut h, "Starter lease");
        h.get_all_by_label_contains("Rent it to them").next().unwrap().click();
        h.run_steps(3);
        assert!(h.state().village.owners.is_none(), "{}", h.state().status);
        assert_eq!(h.state().village.venture.promise(Who::Center).unwrap().done, 1);
    }

    /// Investors never take less than they ask for, and a player who brings more owns more.
    #[test]
    fn a_player_can_bring_more_of_the_owners_money() {
        let mut h = window(Options { seed: Some(5), until: Some("loan".into()), ..Default::default() });
        let v = &h.state().village.venture;
        let (asked, still) = (v.asked, v.still_to_pay());
        assert_eq!(v.share(), asked);
        for key in [egui::Key::ArrowLeft, egui::Key::ArrowRight, egui::Key::ArrowRight] {
            h.get_all_by(|n| n.role() == egui::accesskit::Role::Slider).nth(2).unwrap().focus();
            h.run_steps(1);
            h.key_press(key);
            h.run_steps(2);
            assert!(h.state().village.venture.share() >= asked);
        }
        let v = &h.state().village.venture;
        assert!((v.share() - asked - 0.02).abs() < 1e-6 && v.still_to_pay() > still, "{} {}", v.share(), v.still_to_pay());
        press(&mut h, "Sign the loan and build");
        while h.state().village.venture.stage < Stage::Building {
            h.state_mut().step_once();
        }
        assert!((h.state().village.venture.owned() - asked - 0.02).abs() < 1e-3, "{}", h.state().village.venture.owned());
    }

    /// Two places are enough for one person. A third makes the game ask for a manager.
    #[test]
    fn a_manager_can_be_hired_once_there_is_too_much_to_look_after() {
        let mut h = window(Options { seed: Some(5), until: Some("open".into()), second: true, ..Default::default() });
        let real = h.state_mut();
        real.holding.list_lots(&real.village, vec![super::super::tests::lot(life_towers::city::LotUse::Shops)]);
        let third = real.holding.on_lot(&real.village, &real.holding.city(&real.village).lots[0]).unwrap();
        real.buy(third);
        assert_eq!(real.village.number, 2, "{}", real.status);
        for _ in 0..6 * 365 {
            let v = &mut h.state_mut().village.venture;
            match v.stage {
                Stage::Planning | Stage::Refused => drop(v.submit()),
                Stage::Ready => drop(v.close_loan()),
                Stage::Open => break,
                _ => {}
            }
            h.state_mut().step_once();
        }
        h.state_mut().step_once();
        h.state_mut().running = false;
        h.state_mut().tab = None;
        assert_eq!(h.state().holding.yours(&h.state().village), 3, "{}", h.state().status);
        h.run_steps(3);
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Too little time for this place").click();
        h.run_steps(3);
        assert_eq!(h.state().tab, Some(Tab::Tenants));
        h.get_by_label_contains("a month of rent, and the neighbors");
        press(&mut h, "An experienced manager");
        assert_eq!(h.state().village.venture.manager, Some(1), "{}", h.state().status);
        assert!(h.query_by_label("I pick them myself").is_none(), "a manager picks the tenants");
        h.state_mut().step_once();
        h.run_steps(3);
        assert!(h.query_by_label_contains("a month of rent, and the neighbors").is_none() && h.query_by_label("Too little time for this place").is_none());
        press(&mut h, "You do");
        assert_eq!(h.state().village.venture.manager, None);
        press(&mut h, "I pick them myself");
        assert!(!h.state().village.world.letting_agent);
        assert_eq!(h.state().holding.imbalance(&h.state().village), 0);
    }

    #[test]
    fn the_forecast_follows_the_plan() {
        let mut h = window(Options { seed: Some(4), ..Default::default() });
        let before = h.state().outlook.cost;
        press(&mut h, "Restore the main school building");
        h.run_steps(2);
        assert!(h.state().outlook.cost != before);
        press(&mut h, "Results");
        assert!(h.get_all_by_label_contains("Restoring the school").count() == 1);
        press(&mut h, "Finished");
        assert!(h.state().preview);
    }

    #[test]
    fn keys_open_and_shut_the_dock() {
        let mut h = window(Options { seed: Some(4), ..Default::default() });
        assert_eq!(h.state().tab, Some(Tab::Shops), "planning starts with the buildings");
        for (key, tab) in [(egui::Key::Num2, Tab::Homes), (egui::Key::Num0, Tab::Results), (egui::Key::Num9, Tab::City)] {
            h.key_press(key);
            h.run_steps(2);
            assert_eq!(h.state().tab, Some(tab));
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert_eq!(h.state().tab, None);
    }

    /// A third building after opening day, from the dock to the builders.
    #[test]
    fn a_new_building_is_tried_on_the_map_before_it_is_paid_for() {
        let mut h = window(Options { seed: Some(7), until: Some("settled".into()), ..Default::default() });
        assert_eq!(h.state().tab, None, "the map is clear when nothing is asked");
        press(&mut h, "Shops");
        h.get_all_by_label("Place it").last().unwrap().click();
        h.run_steps(3);
        assert!(h.state().placing.is_some());
        press(&mut h, "Cancel");
        assert!(h.state().placing.is_none() && h.state().village.venture.addition.is_none());
        press(&mut h, "Shops");
        h.get_all_by_label("Place it").last().unwrap().click();
        h.run_steps(3);
        press(&mut h, "Build it");
        let v = &h.state().village.venture;
        assert_eq!(v.addition.map(|a| a.plan.buildings), Some(3), "{}", h.state().status);
        assert_eq!(v.imbalance(), 0);
        for tab in Tab::ALL {
            h.state_mut().tab = None;
            press(&mut h, tab.name());
            assert_eq!(h.state().tab, Some(tab));
        }
    }
}
