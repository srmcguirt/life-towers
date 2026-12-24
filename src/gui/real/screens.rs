//! The panels: what the player plans, what the city and the neighbors make of it, and where
//! the money is.

use bevy_egui::egui::{self, Color32, RichText, Sense, vec2};
use egui_plot::{HoverPosition, Line, Plot, PlotPoints};
use life_towers::history::decimal_year;
use life_towers::site::layout;
use life_towers::site::venture::{Account, Month, Refusal};
use life_towers::site::{Stage, dollars};
use life_towers::world::Money;

use super::super::office::note;
use super::super::theme;
use super::{Eye, Real, kit, projects};

const SPEEDS: [(&str, f32); 4] = [("1 day", 1.0), ("1 week", 7.0), ("1 month", 30.0), ("3 months", 91.0)];

pub(super) fn money(m: Money) -> String {
    let d = dollars(m);
    let sign = if d < -0.5 { "-" } else { "" };
    let a = d.abs();
    if a >= 1e6 { format!("{sign}${:.2}M", a / 1e6) } else if a >= 1e4 { format!("{sign}${:.0}k", a / 1e3) } else { format!("{sign}${a:.0}") }
}

pub(super) fn grey(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).color(theme::TEXT_SECONDARY));
}

fn wait(days: Option<u32>, from: u32) -> String {
    match days {
        Some(d) if d <= from => "done".to_owned(),
        Some(d) => format!("{:.1} years from now", (d - from) as f32 / 365.0),
        None => "not within 25 years".to_owned(),
    }
}

/// A share as a bar with its figure beside it.
fn meter(ui: &mut egui::Ui, share: f64, color: Color32, text: String) {
    ui.horizontal(|ui| {
        let (r, painter) = ui.allocate_painter(vec2(170.0, 14.0), Sense::hover());
        let bar = r.rect.shrink2(vec2(0.0, 2.0));
        painter.rect_filled(bar, 3.0, theme::VACANT);
        painter.rect_filled(bar.with_max_x(bar.left() + bar.width() * share.clamp(0.0, 1.0) as f32), 3.0, color);
        ui.label(text);
    });
}

impl Real {
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.advance(&ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) && ctx.memory(|m| m.focused().is_none()) {
            self.running = !self.running;
        }
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    note(ui, "Map: OpenStreetMap contributors, U.S. Geological Survey, City of Chesapeake");
                });
            });
        });
        egui::Panel::left("project").default_size(330.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.project_panel(ui));
        });
        egui::Panel::right("money").default_size(350.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.money_panel(ui));
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.view(ui));
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(&self.site.name);
            grey(ui, &self.site.address);
            ui.separator();
            let over = self.holding.projects(&self.village).iter().all(|v| v.venture.stage >= Stage::Sold);
            if ui.add_enabled(!over, egui::Button::new(if self.running { "Pause" } else { "Run" })).clicked() {
                self.running = !self.running;
            }
            ui.label("Each second:");
            for (name, speed) in SPEEDS {
                ui.selectable_value(&mut self.speed, speed, name);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Office towers").on_hover_text("Leave for the career in made-up cities. This project is not saved.").clicked() {
                    self.leave = Some(vec!["--start".into(), "1".into()]);
                }
                if ui.button("Start over").on_hover_text("The same site with different luck.").clicked() {
                    let (eye, screen, places) = (self.eye, self.screen, std::mem::take(&mut self.places));
                    *self = Real::new(super::Options { seed: Some(self.seed + 1), plan: Some(self.plan), ..Default::default() });
                    (self.eye, self.goal, self.screen, self.places) = (eye, eye, screen, places);
                }
            });
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let v = &self.village.venture;
            let tile = |ui: &mut egui::Ui, label: &str, value: String, tip: &str| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new(label).small().color(theme::TEXT_SECONDARY));
                    ui.label(RichText::new(value).size(17.0).strong());
                })
                .response
                .on_hover_text(tip);
                ui.add_space(12.0);
            };
            tile(ui, "Date", v.date().to_string(), "");
            tile(ui, "Stage", projects::stage_name(v, v.stage).to_owned(), "");
            tile(ui, "Your cash", money(v.balance(Account::Holding)), "In your holding company, out of reach of the project's bank.");
            tile(ui, "You have put in", money(v.you.paid_in), "Your own capital in the project so far.");
            tile(ui, "You have got back", money(v.you.received), "Payments from the project to you as an owner. Your fees come on top.");
            tile(ui, "Project's loan", money(v.loan.owed), "Owed by the project's own company. The bank can take the project, and nothing else of yours.");
            tile(ui, "Project's value", money(v.value()), "What a buyer would pay today.");
            tile(ui, "Local support", format!("{:.0} of 100", v.support), "How the neighbors feel about the project.");
            if v.stage == Stage::Open {
                tile(ui, "Shops let", format!("{} of {}", v.shops.let_bays, v.shops.bays), "");
            }
            tile(ui, "Economy", self.village.world.cycle.phase.name().to_owned(), "Recessions make tenants scarce, homes slow to sell and buyers careful.");
        });
    }

    // ---- left: the project --------------------------------------------------

    fn project_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        self.projects_list(ui);
        ui.add_space(8.0);
        self.next_step(ui);
        ui.add_space(8.0);
        self.support(ui);
        ui.add_space(8.0);
        let stage = self.village.venture.stage;
        if stage <= Stage::Ready {
            self.planner(ui);
        } else if stage == Stage::Open || self.village.venture.opened.is_some() {
            self.tenant_list(ui);
        }
        ui.add_space(8.0);
        self.road(ui);
        ui.add_space(8.0);
        ui.strong("What happened");
        let v = &self.village.venture;
        for (day, text) in v.news.iter().rev().take(14) {
            note(ui, format!("{}: {text}", v.date_on(*day)));
        }
    }

    fn act(&mut self, result: Result<(), Refusal>, go: bool) {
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
    fn next_step(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new().fill(Color32::from_gray(0x22)).stroke(egui::Stroke::new(1.0, theme::VACANT)).corner_radius(5.0).inner_margin(9.0).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let v = &self.village.venture;
            let stage = v.stage;
            ui.label(RichText::new(projects::stage_name(v, stage)).size(16.0).strong());
            let main = |text: &str| egui::Button::new(RichText::new(text).color(theme::GLYPH_INK)).fill(theme::MINE);
            if v.trouble.is_some() {
                self.trouble(ui);
            }
            let v = &self.village.venture;
            match stage {
                Stage::Planning => {
                    ui.label(&self.site.story);
                    let fee = money(life_towers::site::usd(self.site.pursuit.bid));
                    let send = if self.site.land.ready {
                        grey(ui, format!("The seller asks {} for the land. You pay it when the loan is signed.", money(life_towers::site::usd(self.site.land.price))));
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
                        Stage::Design => "Architects draw the plans and the city checks them. Shops can already sign up.",
                        Stage::Closing => "Lawyers for you, the investors and the bank are agreeing the loan.",
                        _ => "Machines are getting the site ready.",
                    };
                    ui.label(what);
                    grey(ui, format!("{} days to go", v.left));
                }
                Stage::Rezoning => {
                    ui.label("Most of the land is zoned for houses only. The council has to vote on your plan, and listens to the neighbors.");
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
                    let [mut borrow, mut aside] = [(100.0 * v.borrow_share).min(most), 100.0 * v.reserve_share];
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
                    });
                    let v = &self.village.venture;
                    grey(ui, format!("{:.0}% of the shops have signed up. Waiting for more of them gets a bigger loan, but costs time.", 100.0 * v.prelet));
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
                    grey(ui, format!("{} days to go, {} days of delays so far. {:.0}% of the shops have signed up.", v.build_days - v.build_done, v.overrun_days, 100.0 * v.prelet));
                    let can = !v.early_plaza && v.progress() >= 0.3;
                    if ui.add_enabled(can, egui::Button::new(format!("Open the plaza early: {}", money(life_towers::site::usd(self.site.pursuit.early_plaza))))).on_hover_text("Markets and music while the rest is being built. The neighbors get something for their patience.").clicked() {
                        let r = self.village.venture.open_plaza_early();
                        self.act(r, false);
                    }
                }
                Stage::Open => self.owner(ui),
                Stage::Sold => {
                    ui.label(format!("Sold for {}. You put in {} and got back {}, besides your fees.", money(v.sale.unwrap_or(0)), money(v.you.paid_in), money(v.you.received)));
                }
                Stage::Lost => {
                    ui.label("The bank owns this project now. Your holding company still has its other money.");
                }
            }
            if stage <= Stage::Building && ui.button(format!("Hold a community meeting: {}", money(life_towers::site::usd(self.site.pursuit.meeting)))).on_hover_text("Listening to people wins support. The first meetings do the most.").clicked() {
                let r = self.village.venture.meet();
                self.act(r, false);
            }
        });
    }

    fn owner(&mut self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        let (shops, flats) = v.income();
        ui.label(format!("Income before the loan: {} a year from shops, {} from flats.", money(life_towers::site::usd(shops)), money(life_towers::site::usd(flats))));
        let mut cut = v.home_cut;
        if v.plan.townhomes > 0 {
            grey(ui, format!("{:.0} of {} townhomes sold", v.homes_sold.floor(), v.plan.townhomes));
            if v.homes_sold < v.plan.townhomes as f64 {
                grey(ui, format!("The next ones go for {} each.", money(life_towers::site::usd(v.home_price()))));
                ui.horizontal(|ui| {
                    grey(ui, "Home prices:");
                    for (name, c) in [("full", 0.0), ("5% off", 0.05), ("10% off", 0.10), ("15% off", 0.15)] {
                        ui.selectable_value(&mut cut, c, name).on_hover_text("Lower prices sell homes faster, and every sale pays down the building loan.");
                    }
                });
            }
        }
        if v.loan.owed > 0 {
            let cost = v.loan.owed as f64 * v.loan.rate;
            let cost = if v.loan.permanent { 12.0 * dollars(v.loan.payment) } else { dollars(life_towers::site::usd(cost / 100.0)) };
            let times = (shops + flats) / cost.max(1.0);
            let color = if times >= 1.25 { theme::GOOD } else if times >= 1.0 { theme::WARNING } else { theme::CRITICAL };
            meter(ui, times / 2.0, color, format!("income is {times:.1} times the loan's cost"));
            if times < 1.0 {
                let left = v.reserve + v.still_promised();
                grey(ui, format!("It is short of {} a month. Before bills go unpaid there is {} put aside or still promised by you and your investors.", money(v.monthly_gap()), money(left)));
            }
        }
        if v.loan.owed > 0 && !v.loan.permanent {
            ui.label(format!("The building loan of {} is due by {}. A bank would lend {} for the long term on today's income.", money(v.loan.owed), v.date_on(v.loan.due), money(v.permanent_offer())));
        }
        if !v.loan.permanent && v.loan.owed > 0 && v.trouble.is_none() && ui.button("Take a long-term loan").on_hover_text("Pays off the building loan at a lower rate. Anything left over goes to the owners.").clicked() {
            let r = self.village.venture.refinance();
            self.act(r, true);
        }
        self.village.venture.cut_home_price(cut);
        let v = &self.village.venture;
        let left = v.sale_proceeds();
        if !self.sure {
            let sell = ui.add_enabled(left >= 0, egui::Button::new(format!("Sell this project for about {}", money(v.value()))));
            if sell.on_disabled_hover_text(format!("That would not cover its debts: {} is missing.", money(-left))).clicked() {
                self.sure = true;
            }
        } else {
            ui.label(format!("The owners would share {} after the loan and costs. There is no way back.", money(left)));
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
        ui.label(RichText::new(format!("In trouble: the bank takes over in {} days", t.until.saturating_sub(v.day))).color(theme::CRITICAL).strong());
        ui.label(if t.loan_due {
            format!("The loan of {} is due. A bank would lend {} today, which leaves you {} short.", money(v.loan.owed), money(v.permanent_offer()), money(v.short_of_new_loan()))
        } else {
            format!("Bills of {} are late, and you and your investors have put in all you promised.{}", money(v.behind()), if v.stage == Stage::Building { " The builders have stopped work." } else { "" })
        });
        let (can, wait, worth) = (v.balance(Account::Holding) >= mine, v.bank_would_wait(), v.value());
        let put = ui.add_enabled(can, egui::Button::new(RichText::new(format!("Put in {}", money(mine))).color(theme::GLYPH_INK)).fill(theme::MINE));
        let put = put.on_disabled_hover_text(format!("Your holding company only has {}.", money(v.balance(Account::Holding))));
        grey(ui, if theirs > 0 { format!("Your investors would add {}. You can lose this too.", money(theirs)) } else { "Your investors will not add anything: the project is worth less than it owes.".to_owned() });
        let ask = ui.add_enabled(wait, egui::Button::new("Ask the bank for a year"));
        grey(ui, if v.loan.eased { "The bank has already given you time once.".to_owned() } else if wait { "It agrees, because waiting beats selling now. Interest you cannot pay is added to the loan.".to_owned() } else { format!("It refuses: the project is worth {} and owes {}.", money(worth), money(v.loan.owed)) });
        let give = ui.button("Give it to the bank").on_hover_text("You lose what you put in. Your holding company keeps the rest of its money.");
        ui.separator();
        if put.clicked() {
            let r = self.village.venture.rescue();
            self.act(r, true);
        } else if ask.clicked() {
            let r = self.village.venture.ask_for_time();
            self.act(r, true);
        } else if give.clicked() {
            let r = self.village.venture.give_up();
            self.act(r, false);
        }
    }

    fn support(&self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        ui.strong("Local support");
        let color = if v.support >= 55.0 { theme::GOOD } else if v.support >= 40.0 { theme::WARNING } else { theme::CRITICAL };
        let word = if v.support >= 65.0 { "behind you" } else if v.support >= 50.0 { "mostly for it" } else if v.support >= 38.0 { "divided" } else { "against it" };
        meter(ui, v.support / 100.0, color, format!("{:.0}, {word}", v.support));
        let plan = if v.stage <= Stage::Ready { self.plan } else { v.plan };
        let mut why = vec![
            (if plan.keep_school { "keeping the old school" } else { "tearing the old school down" }, if self.site.school.floor_area == 0.0 { 0.0 } else if plan.keep_school { 14.0 } else { -8.0 }),
            ("open space", 24.0 * (plan.open_space(self.site) - 0.5).clamp(-0.4, 0.4)),
            (if plan.local_first { "local shops first" } else { "chains first" }, if plan.local_first { 7.0 } else { -3.0 }),
        ];
        let homes = -(0.3 * (plan.homes(self.site) as f64 - 45.0)).max(0.0);
        let asks = -3.0 * (plan.free_land as i32 + plan.city_park as i32) as f64;
        why.extend([("many homes", homes), ("asking the city for money", asks), ("what you did since", v.goodwill)]);
        why.retain(|w| w.1.abs() >= 0.5);
        note(ui, format!("Out of 50: {}.", why.iter().map(|(what, by)| format!("{what} {by:+.0}")).collect::<Vec<_>>().join(", ")));
        note(ui, "It sways the council's vote, how fast homes sell and how many customers the shops get.");
    }

    fn planner(&mut self, ui: &mut egui::Ui) {
        let s = self.site;
        ui.strong("Your plan");
        let p = &mut self.plan;
        if s.school.floor_area > 0.0 {
            ui.radio_value(&mut p.keep_school, false, "Clear the site and build new");
            ui.radio_value(&mut p.keep_school, true, "Restore the main school building").on_hover_text("It becomes the market hall, with shops below and offices above. State and federal tax credits for old buildings pay for part of it.");
        }
        egui::Grid::new("plan").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
            grey(ui, "Buildings with shops");
            let most = p.most_buildings(s);
            ui.add(egui::Slider::new(&mut p.buildings, 1..=most));
            ui.end_row();
            grey(ui, "Townhomes to sell");
            // One notch for each row. The last row is shorter.
            let (row, most) = (s.townhomes.row, s.townhomes.most);
            let mut rows = p.townhomes.div_ceil(row);
            ui.add(egui::Slider::new(&mut rows, 0..=most.div_ceil(row)).custom_formatter(|n, _| (n as u32 * row).min(most).to_string()).custom_parser(|t| t.parse::<f64>().ok().map(|n| (n / row as f64).ceil())));
            p.townhomes = (rows * row).min(most);
            ui.end_row();
        });
        if s.flats.per_building > 0 {
            ui.checkbox(&mut p.flats, "Flats above the new shops");
        }
        ui.checkbox(&mut p.local_first, "Local businesses first").on_hover_text("Popular, but they take longer to sign up than chains.");
        if !s.land.ready {
            ui.checkbox(&mut p.free_land, "Ask the city for the land for $1");
            ui.checkbox(&mut p.city_park, "Ask the city to pay for the plaza and park");
        }
        *p = p.sensible(s);
        let plan = *p;
        grey(ui, format!("{:.0}% of the {:.1} acres stays open. {} homes, {:.0} sq ft of shops and offices, {:.0} parking spaces.", 100.0 * plan.open_space(s), s.land.acres, plan.homes(s), plan.floor_space(s), plan.stalls(s)));
        if !s.land.ready {
            meter(ui, plan.fit(s) / 100.0, theme::SERIES_A, format!("{:.0}, fits the city's plan", plan.fit(s)));
        }
        if self.village.venture.stage >= Stage::Design && plan != self.village.venture.plan {
            ui.label(RichText::new("The council approved a different plan. Going back on it costs support.").color(theme::WARNING));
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

    fn tenant_list(&self, ui: &mut egui::Ui) {
        ui.strong("Your tenants");
        let w = &self.village.world;
        let plan = self.village.venture.plan;
        if w.portfolio().suites == 0 {
            grey(ui, "The shops belong to somebody else now.");
            return;
        }
        egui::Grid::new("tenants").num_columns(3).min_col_width(10.0).spacing([8.0, 2.0]).show(ui, |ui| {
            for b in 0..plan.buildings as usize {
                for f in 0..plan.letting_floors(b as u32) as usize {
                    for x in 0..life_towers::site::village::BAYS {
                        let v = w.idx(b, f, x);
                        if w.anchor_of(v) != v {
                            continue;
                        }
                        let Some(i) = w.business_at(v) else { continue };
                        let k = w.pop.sector[i];
                        let (r, painter) = ui.allocate_painter(vec2(10.0, 12.0), Sense::hover());
                        painter.rect_filled(r.rect.shrink2(vec2(0.0, 1.0)), 2.0, theme::SECTOR_COLORS[k.idx()]);
                        ui.label(life_towers::business_name(w.pop.uid[i], k)).on_hover_text(k.name());
                        grey(ui, format!("${:.0} per sq ft", self.village.per_foot(w.pop.lease[i].rent, w.bays_of(v))));
                        ui.end_row();
                    }
                }
            }
        });
        let p = w.portfolio();
        if p.let_suites < p.suites {
            let n = p.suites - p.let_suites;
            grey(ui, if n == 1 { "1 shop unit is empty".to_owned() } else { format!("{n} shop units are empty") });
        }
    }

    /// Every stage from the first drawing to the first sale, and where the project is.
    fn road(&self, ui: &mut egui::Ui) {
        ui.strong("The road to opening day");
        let v = &self.village.venture;
        let now = if v.stage == Stage::Refused { Stage::Rezoning } else { v.stage };
        for s in [Stage::Planning, Stage::Selection, Stage::Diligence, Stage::Rezoning, Stage::Design, Stage::Ready, Stage::Clearing, Stage::Building, Stage::Open] {
            if s == Stage::Rezoning && self.site.land.ready {
                continue;
            }
            let here = s == now || (s == Stage::Ready && now == Stage::Closing);
            let (mark, color) = if here { (">", theme::MINE) } else if s < now { ("+", theme::TEXT_SECONDARY) } else { ("-", theme::OTHER) };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(mark).monospace().color(color));
                ui.label(RichText::new(projects::stage_name(v, s)).color(if here { Color32::WHITE } else { theme::TEXT_SECONDARY }));
            });
        }
    }

    // ---- right: the money ---------------------------------------------------

    fn money_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        let v = &self.village.venture;
        let o = &self.outlook;
        let ended = v.stage >= Stage::Sold;
        if !ended {
            ui.strong("If all goes to plan");
            note(ui, "Every vote won, no surprises, sold ten years after opening. This is what you would show investors. Real projects seldom go this smoothly.");
            egui::Grid::new("outlook").num_columns(2).spacing([10.0, 2.0]).show(ui, |ui| {
                let mut row = |k: &str, value: String| {
                    grey(ui, k);
                    ui.label(value);
                    ui.end_row();
                };
                row("Cost of the project", money(o.cost));
                row("Worth when finished", money(o.worth));
                row("First rent", wait(o.first_rent, v.day));
                row("First payment to owners", wait(o.first_payout, v.day));
                row("All money back", wait(o.money_back, v.day));
                row("You put in", money(o.player_in));
                row("You end up ahead by", money(o.player_out - o.player_in));
                let yearly = |r: Option<f64>| r.map_or("none".to_owned(), |r| format!("{:.1}% a year", 100.0 * r));
                row("Your return", yearly(o.player_return));
                row("Your investors' return", yearly(o.investor_return));
            });
            if o.worth < o.cost {
                ui.label(RichText::new("It would be worth less than it costs. Only grants, tax credits and fees make this work.").color(theme::WARNING));
            }
            if o.opened.is_none() {
                ui.label(RichText::new("Your holding company cannot pay its share of this plan. Borrow more, put less aside or build less.").color(theme::CRITICAL));
            }
            if o.lost {
                ui.label(RichText::new("Even if all goes well, this plan cannot pay off its loan.").color(theme::CRITICAL));
            }
            ui.add_space(8.0);
            self.bad_times(ui);
        }
        ui.add_space(8.0);
        self.chart(ui);
        ui.add_space(8.0);
        self.companies(ui);
        ui.add_space(8.0);
        let v = &self.village.venture;
        ui.strong("What it costs");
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
    }

    /// The same plan in a hundred slumps.
    fn bad_times(&self, ui: &mut egui::Ui) {
        let o = &self.slump;
        ui.strong("If a slump like 2008 hits");
        let when = if self.village.venture.stage < Stage::Building { "around the building work" } else { "in the coming year" };
        note(ui, format!("A hundred tries at a slump that begins {when}, some milder than 2008 and some worse. You ask the bank for time and put in more money while you can."));
        let color = if o.lost >= 15 { theme::CRITICAL } else if o.lost >= 4 { theme::WARNING } else { theme::GOOD };
        meter(ui, o.lost as f64 / 100.0, color, format!("the bank takes it {} times in 100", o.lost));
        egui::Grid::new("slump").num_columns(2).spacing([10.0, 2.0]).show(ui, |ui| {
            let mut row = |k: &str, value: String| {
                grey(ui, k);
                ui.label(value);
                ui.end_row();
            };
            row("You have to add money", format!("{} times in 100", o.added));
            row("You usually end up with", format!("{}{}", if o.typical > 0 { "+" } else { "" }, money(o.typical)));
            row("In the worst ten", format!("{}{} or less", if o.bad > 0 { "+" } else { "" }, money(o.bad)));
        });
        if o.lost >= 4 && self.village.venture.stage <= Stage::Ready {
            note(ui, "Borrowing less and putting cash aside before you sign lowers the danger.");
        }
    }

    fn chart(&self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        ui.strong("Your money, in and out, since the start");
        let lines = [("So far", theme::SERIES_A), ("If all goes to plan", theme::OTHER)];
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
            .y_axis_formatter(|mark, _| money(life_towers::site::usd(mark.value)))
            .label_formatter(|hover| match hover {
                HoverPosition::NearDataPoint { plot_name, position, .. } => Some(format!("{plot_name}\n{:.0}\n{}", position.x.floor(), money(life_towers::site::usd(position.y)))),
                HoverPosition::Elsewhere { .. } => None,
            })
            .show(ui, |p| {
                if v.stage < Stage::Sold {
                    p.line(Line::new(lines[1].0, points(&self.outlook.months)).color(lines[1].1).width(2.0));
                }
                p.line(Line::new(lines[0].0, points(&v.months)).color(lines[0].1).width(2.0));
            });
        note(ui, "It dips for years before it rises: first your own money, then the bank's, then tenants, and only then you.");
    }

    fn companies(&self, ui: &mut egui::Ui) {
        let v = &self.village.venture;
        ui.strong("Your companies");
        let line = |ui: &mut egui::Ui, depth: f32, name: &str, cash: Money, tip: &str| {
            ui.horizontal(|ui| {
                ui.add_space(depth * 16.0);
                ui.label(name);
                grey(ui, money(cash));
            })
            .response
            .on_hover_text(tip);
        };
        line(ui, 0.0, "Your holding company", v.balance(Account::Holding), "Owns the others. Lenders to a project cannot reach it.");
        line(ui, 1.0, "Development company", v.balance(Account::Development), "Earns a fee for getting the project built. More than half of it goes to staff.");
        line(ui, 1.0, "Management company", v.balance(Account::Management), "Earns a share of the rents for running the village.");
        line(ui, 1.0, &format!("{} LLC", self.site.name), v.balance(Account::Project), "Owns the land and the buildings and owes the bank. If it fails, only it fails.");
        ui.horizontal(|ui| {
            ui.add_space(32.0);
            let joined = v.stage >= Stage::Design && v.stage != Stage::Lost;
            note(ui, if v.investors.paid_in > 0 { format!("owned {:.0}% by you, {:.0}% by investors who put in {}", 100.0 * v.owned(), 100.0 - 100.0 * v.owned(), money(v.investors.paid_in)) } else if joined { "your investors are in, but have not paid yet".to_owned() } else { "all yours until investors join after the vote".to_owned() });
        });
        note(ui, format!("Money the project pays out goes in this order: {:.0}% a year on everyone's capital, then the capital itself, then {:.0}% of the rest to you for running it and the remainder by share.", 100.0 * self.site.player.preferred, 100.0 * self.site.player.promote));
    }

    // ---- the picture ----------------------------------------------------------

    fn view(&mut self, ui: &mut egui::Ui) {
        let area = ui.max_rect();
        let r = ui.interact(area, ui.id().with("view"), Sense::click_and_drag());
        let (shift, scroll, pinch) = ui.input(|i| (i.modifiers.shift, i.smooth_scroll_delta.y, i.zoom_delta()));
        if r.dragged() {
            let orbit = r.dragged_by(egui::PointerButton::Secondary) || shift;
            self.goal.drag(r.drag_delta(), orbit, self.screen.y);
            self.eye = Eye { far: self.eye.far, ..self.goal };
        }
        if r.hovered() {
            self.goal.zoom(scroll + 400.0 * (pinch - 1.0));
        }
        if self.labels {
            self.signs(ui, area);
        }
        egui::Area::new("camera".into()).fixed_pos(area.left_top() + vec2(10.0, 10.0)).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.village.venture.stage < Stage::Open {
                        ui.selectable_value(&mut self.preview, false, "Today");
                        ui.selectable_value(&mut self.preview, true, "Finished").on_hover_text("The village as this plan would build it.");
                        ui.separator();
                    }
                    for (name, eye) in [("Site", Eye::over(self.site)), ("Plaza", Eye::PLAZA), ("Neighborhood", Eye::AREA)] {
                        if ui.button(name).clicked() {
                            self.goal = eye;
                        }
                    }
                    ui.checkbox(&mut self.labels, "Names");
                });
                note(ui, "Drag to move, right-drag to turn, scroll to zoom");
            });
        });
    }

    /// Names over the real places nearby, and over the village's own shops.
    fn signs(&self, ui: &egui::Ui, area: egui::Rect) {
        let painter = ui.painter_at(area);
        let mut taken: Vec<egui::Rect> = Vec::new();
        let mut put = |at: bevy::math::Vec3, text: &str, reach: f32, color: Color32| {
            let Some((p, far)) = self.eye.project(at, self.screen) else { return };
            if far > reach || !area.contains(p) {
                return;
            }
            let g = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.0), Color32::WHITE);
            let r = egui::Rect::from_center_size(p, g.size() + vec2(12.0, 5.0));
            if !area.contains_rect(r) || taken.iter().any(|t| t.intersects(r)) {
                return;
            }
            painter.rect_filled(r, 3.0, Color32::from_black_alpha(175));
            painter.rect_filled(egui::Rect::from_min_size(r.min, vec2(3.0, r.height())), 1.0, color);
            painter.galley(r.min + vec2(7.0, 2.5), g, Color32::WHITE);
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
        if v.stage < Stage::Clearing && !self.preview && self.site.school.floor_area > 0.0 {
            put(kit::at(layout::SCHOOL.at, 19.0), "Old Deep Creek school", 900.0, theme::MINE);
        } else if self.eye.far > 170.0 {
            put(kit::at(self.look(&self.village).plan.layout(self.site).plaza.at, 22.0), &self.site.name, 1600.0, theme::MINE);
        }
        for other in self.holding.projects(&self.village).into_iter().map(|v| &v.venture).filter(|o| o.site.id != self.site.id) {
            put(kit::at(other.plan.layout(other.site).shops[0].at, 16.0), &other.site.name, 1600.0, theme::MINE);
        }
        for (name, p) in &self.places {
            put(kit::at(*p, 11.0), name, 1000.0, theme::OTHER);
        }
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

    fn press(h: &mut Harness<'static, Real>, label: &str) {
        h.get_by_label_contains(label).click();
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
        h.run_steps(3);
    }

    /// From the old school to a sale, with nothing but the buttons.
    #[test]
    fn a_player_can_build_and_sell_the_village_from_the_panels() {
        let mut h = window(Options { seed: Some(3), ..Default::default() });
        press(&mut h, "Restore the main school building");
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
        press(&mut h, "10% off");
        assert_eq!(h.state().village.venture.home_cut, 0.10);
        for _ in 0..330 {
            h.state_mut().step_once();
            way_out(&mut h);
        }
        h.run_steps(3);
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
            press(&mut h, "Take a long-term loan");
        }
        assert!(h.state().village.venture.loan.permanent, "{}", h.state().status);
        press(&mut h, "Sell this project");
        assert_eq!(h.state().village.venture.stage, Stage::Open, "it asks first");
        press(&mut h, "Sell it");
        assert_eq!(h.state().village.venture.stage, Stage::Sold);
    }

    #[test]
    fn the_forecast_follows_the_plan() {
        let mut h = window(Options { seed: Some(4), ..Default::default() });
        let before = h.state().outlook.cost;
        press(&mut h, "Restore the main school building");
        h.run_steps(2);
        assert!(h.state().outlook.cost != before);
        assert!(h.get_all_by_label_contains("Restoring the school").count() == 1);
        press(&mut h, "Finished");
        assert!(h.state().preview);
    }
}
