//! Work for other companies: who needs a building, what each contract would bring, and how the
//! jobs that the player has taken on are doing.

use std::collections::BTreeSet;

use bevy_egui::egui::{self, Align2, Color32, RichText, vec2};
use life_towers::city::CityData;
use life_towers::history::Date;
use life_towers::site::jobs::{Contract, Job, JobOdds, Offer, Step};
use life_towers::site::venture::{Account, MONTH, Refusal};
use life_towers::world::Money;

use super::super::office::years;
use super::Real;
use super::dock::{DOCK, GREEN, GREY, RED, TOP, WARN, main, months};
use super::screens::{explain, grey, meter, money, note, table, title};
use super::town::count;

/// What the page is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// An offer, by its city and the month it came up in.
    Offer(String, u32),
    Job(u32),
}

/// The month, and how many cities, jobs, projects and lots there are. Offers only change with these.
type Known = (u32, [usize; 4]);

#[derive(Default)]
pub struct Work {
    pub open: bool,
    pub pick: Option<Pick>,
    pub offers: Vec<Offer>,
    known: Option<Known>,
    /// How the offer that is open would turn out, and the month and the player's time that was worked out for.
    odds: Option<(Pick, u32, f64, Vec<(Contract, JobOdds)>)>,
    /// Offers that the player has heard of.
    told: BTreeSet<(String, u32)>,
}

impl Work {
    pub fn at(open: bool) -> Work {
        Work { open, ..Work::default() }
    }
}

/// The town without its state or country.
fn town(slug: &str) -> &'static str {
    CityData::named(slug).map_or("", |c| c.name.split(',').next().unwrap_or(&c.name))
}

/// "a clinic of 9,400 sq ft in Leland"
fn wish(o: &Offer) -> String {
    format!("{} of {} sq ft in {}", o.kind.name(), count(o.size), town(&o.city))
}

/// What a contract asks of the player, in a sentence.
fn about(c: Contract) -> &'static str {
    match c {
        Contract::Manage => "Get the full fee, then a small one each month for looking after the building.",
        Contract::Share => "Take a smaller fee now, for a part of the profit until the owners sell.",
        Contract::Land => "Buy the land first. The company pays you rent for it, and one day the building is yours.",
    }
}

fn tried(n: u32) -> String {
    match n {
        0 => "almost never".to_owned(),
        1 => "once in 100".to_owned(),
        n => format!("{n} times in 100"),
    }
}

impl Real {
    fn day_name(&self, day: u32) -> Date {
        Date::after(self.site.start.0, day as u64)
    }

    fn today_is(&self) -> u32 {
        self.village.world.tick as u32
    }

    /// Look for new offers if there could be any.
    pub fn look_for_work(&mut self) {
        let lots = self.holding.open_cities().filter_map(|c| self.holding.city_named(c)).map(|c| c.lots.len()).sum();
        let month = self.today_is() / MONTH;
        let same = [self.holding.open_cities().count(), self.holding.jobs.all.len(), self.holding.projects(&self.village).len(), lots];
        if self.work.known == Some((month, same)) {
            return;
        }
        // When only a month has passed, only that month can have brought anybody. The rest is kept, because
        // looking through thousands of lots takes a while.
        let new = month > 0 && self.work.known == Some((month - 1, same));
        self.work.known = Some((month, same));
        let mut offers = std::mem::take(&mut self.work.offers);
        offers.retain(|o| new && self.holding.still_asks(&self.village, o));
        offers.extend(self.holding.open_cities().flat_map(|c| self.holding.job_offers_since(&self.village, c, if new { month } else { 1 })));
        let order = |o: &Offer| (self.holding.open_cities().position(|c| c == o.city), o.month);
        offers.sort_by_key(order);
        self.work.offers = offers;
    }

    /// A company that has just come up with a job for which the player has the record and the time. Each is only told once.
    pub fn new_work(&mut self) -> Option<String> {
        self.look_for_work();
        let time = self.holding.busy(&self.village) + 1.0 <= self.site.managers.yourself as f64;
        let mut text = None;
        for o in &self.work.offers {
            let suits = time && self.holding.can_sign(&self.village, o, Contract::Manage).is_ok();
            if suits && self.work.told.insert((o.city.clone(), o.month)) {
                text = Some(format!("{} wants {} and would pay you to build it. See the list of your projects.", o.client, wish(o)));
            }
        }
        text
    }

    /// The jobs in the list of the player's projects.
    pub fn work_list(&mut self, ui: &mut egui::Ui) {
        self.look_for_work();
        title(ui, "Work for other companies");
        let today = self.today_is();
        let mut go = None;
        for j in self.holding.jobs.running() {
            if ui.selectable_label(false, RichText::new(&j.offer.client).strong()).on_hover_text(j.name()).clicked() {
                go = Some(Pick::Job(j.number));
            }
            ui.indent(("job", j.number), |ui| {
                let (text, color) = self.standing(j, today);
                ui.label(RichText::new(text).color(color));
            });
        }
        let n = self.work.offers.len();
        let text = match n {
            0 => "Nobody needs a building now".to_owned(),
            1 => "1 company needs a building".to_owned(),
            n => format!("{n} companies need a building"),
        };
        let all = ui.button(text).clicked();
        if all || go.is_some() {
            (self.work.open, self.work.pick) = (true, go);
            (self.listing, self.town.open) = (false, false);
        }
    }

    /// How a job is doing, in a line.
    fn standing(&self, j: &Job, today: u32) -> (String, Color32) {
        let r = self.holding.jobs.rules;
        match j.step {
            Step::Building => {
                let ready = j.ready(today);
                if j.behind > 0 {
                    ("You owe your people money".to_owned(), RED)
                } else if ready > j.promised {
                    (format!("{:.0}% built, {} late", 100.0 * j.progress(), years(ready - j.promised)), WARN)
                } else {
                    (format!("{:.0}% built, on time", 100.0 * j.progress()), GREY)
                }
            }
            Step::Open => match j.contract {
                Contract::Share if j.yearly(r) == 0 => ("Open, with no profit to share yet".to_owned(), GREY),
                _ => (format!("Open, brings {} a year", money(j.yearly(r))), GREY),
            },
            Step::Empty if j.contract == Contract::Land && !j.yours => ("Nobody pays rent for your land".to_owned(), WARN),
            Step::Empty => ("The building is empty".to_owned(), WARN),
            Step::Over => ("Over".to_owned(), GREY),
        }
    }

    /// The page with everything about such work.
    pub fn work_page(&mut self, ctx: &egui::Context) {
        if !self.work.open {
            return;
        }
        self.look_for_work();
        // Somebody else may have it by now.
        if let Some(Pick::Offer(city, month)) = &self.work.pick
            && !self.work.offers.iter().any(|o| o.city == *city && o.month == *month)
        {
            self.work.pick = None;
        }
        let mut open = true;
        // Never taller than the room between the top and the dock.
        let high = (ctx.content_rect().height() - TOP - DOCK - 70.0).min(560.0);
        egui::Window::new("Work for other companies").id("work".into()).open(&mut open).collapsible(false).fixed_size([1000.0, high]).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.5 * (TOP + 12.0 - DOCK))).show(ctx, |ui| {
            ui.set_min_size(vec2(ui.available_width(), high));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(270.0);
                    egui::ScrollArea::vertical().id_salt("work list").max_height(high).show(ui, |ui| self.everybody(ui));
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().id_salt(format!("{:?}", self.work.pick)).max_height(high).show(ui, |ui| match self.work.pick.clone() {
                        Some(Pick::Offer(city, month)) => self.offer_page(ui, &city, month),
                        Some(Pick::Job(number)) => self.job_page(ui, number),
                        None => self.how_it_works(ui),
                    });
                });
            });
        });
        self.work.open &= open;
    }

    fn everybody(&mut self, ui: &mut egui::Ui) {
        let today = self.today_is();
        let mut go = None;
        title(ui, "They need a building");
        for o in &self.work.offers {
            let this = Pick::Offer(o.city.clone(), o.month);
            if ui.selectable_label(self.work.pick.as_ref() == Some(&this), RichText::new(&o.client).strong()).clicked() {
                go = Some(this);
            }
            ui.indent(("offer", &o.city, o.month), |ui| {
                grey(ui, format!("{} in {}, fee {}", o.kind.name(), town(&o.city), money(o.fee)));
                if o.size > self.holding.trusted_with(&self.village) {
                    ui.label(RichText::new("Too large for you so far").color(WARN));
                }
            });
        }
        if self.work.offers.is_empty() {
            grey(ui, "Nobody at the moment.");
        }
        // Time stands still when nothing is left to run.
        if self.over() && !self.can_work() && ui.button("Wait for work").on_hover_text("Goes on until a company asks for something that you could build.").clicked() {
            self.wait_for_work();
        }
        explain(ui, "You hear from companies in every city you have looked at on the city map.");
        let (now, done): (Vec<&Job>, Vec<&Job>) = self.holding.jobs.all.iter().partition(|j| j.runs());
        for (name, jobs) in [("Your jobs", now), ("Over", done)] {
            if jobs.is_empty() {
                continue;
            }
            ui.add_space(8.0);
            title(ui, name);
            for j in jobs {
                let this = Pick::Job(j.number);
                if ui.selectable_label(self.work.pick.as_ref() == Some(&this), RichText::new(&j.offer.client).strong()).clicked() {
                    go = Some(this);
                }
                ui.indent(("job page", j.number), |ui| {
                    let (text, color) = if j.runs() { self.standing(j, today) } else { (format!("It {}", made(j.made)), GREY) };
                    ui.label(RichText::new(text).color(color));
                });
            }
        }
        if !self.holding.jobs.all.is_empty() {
            ui.add_space(8.0);
            // Land is not money lost: somebody will buy it.
            let land: Money = self.holding.jobs.all.iter().map(land_of).sum();
            let but = if land > 0 { format!(", without the {} that your land cost", money(land)) } else { String::new() };
            grey(ui, format!("Together they have {} before tax{but}.", made(self.holding.jobs.made() + land)));
        }
        if go.is_some() {
            self.work.pick = go;
        }
    }

    /// Could the player sign for any of the buildings?
    fn can_work(&self) -> bool {
        self.work.offers.iter().any(|o| Contract::ALL.iter().any(|&c| self.holding.can_sign(&self.village, o, c).is_ok()))
    }

    /// Let time pass when nothing else is left to do.
    fn wait_for_work(&mut self) {
        for _ in 0..5 * 12 {
            (0..MONTH).for_each(|_| self.step_once());
            self.look_for_work();
            if self.can_work() {
                break;
            }
        }
    }

    fn how_it_works(&self, ui: &mut egui::Ui) {
        title(ui, "They pay, you build");
        for line in [
            "1.  A company needs a building. It pays for all of it, and pays you a fee in parts.",
            "2.  You promise a day. Extra costs and late days come out of your fee, but never more than all of it.",
            "3.  With the job goes a contract that brings you money for years:",
        ] {
            ui.label(line);
        }
        ui.indent("contracts", |ui| {
            for c in Contract::ALL {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(c.name()).strong());
                    ui.label(about(c));
                });
            }
        });
        ui.add_space(6.0);
        self.time_left(ui, false);
        let sizes = &self.holding.jobs.rules.trust.sizes;
        let have = self.holding.finished(&self.village) as f64;
        table(ui, "trust", sizes.iter().map(|&[n, size]| {
            let you = if sizes.iter().rfind(|s| have >= s[0]).is_some_and(|s| s[0] == n) { ", as you have" } else { "" };
            (format!("With {} finished{you}", match n as u32 { 0 => "nothing".to_owned(), 1 => "1 building".to_owned(), n => format!("{n} buildings") }), format!("up to {} sq ft", count(size)))
        }).collect::<Vec<_>>());
        explain(ui, "Companies trust you with more once you have finished buildings, your own or for others. Investors count these jobs too, but less than places of your own.");
    }

    /// Says how much the player looks after, and warns if that is too much, or would be with one more job.
    fn time_left(&self, ui: &mut egui::Ui, more: bool) {
        let (busy, time) = (self.holding.busy(&self.village), self.site.managers.yourself);
        let text = format!("You have time for {time} places or jobs, and look after {} now.", tidy(busy));
        let over = busy > time as f64;
        if !over && !(more && busy + 1.0 > time as f64) {
            ui.label(text);
            return;
        }
        let why = if over { "Things go wrong more often" } else { "With one more, things go wrong more often" };
        // Whatever would help.
        let what = if !over || self.holding.jobs.running().any(|j| j.step == Step::Building && !j.helper) {
            "pay somebody to run a job"
        } else if self.holding.yours(&self.village) > 0 {
            "find a manager for a place under Tenants"
        } else {
            "stop looking after a building"
        };
        ui.label(RichText::new(format!("{text} {why}. To have more time, {what}.")).color(WARN));
    }

    fn offer_page(&mut self, ui: &mut egui::Ui, city: &str, month: u32) {
        let Some(o) = self.work.offers.iter().find(|o| o.city == city && o.month == month).cloned() else { return };
        let r = self.holding.jobs.rules;
        let (this, now, busy) = (Pick::Offer(city.to_owned(), month), self.today_is() / MONTH, self.holding.busy(&self.village));
        if self.work.odds.as_ref().is_none_or(|x| x.0 != this || (x.1, x.2) != (now, busy)) {
            let odds = Contract::ALL.into_iter().filter(|&c| o.has(r, c)).map(|c| (c, self.holding.job_odds(&self.village, &o, c))).collect();
            self.work.odds = Some((this, now, busy, odds));
        }
        let odds = &self.work.odds.as_ref().expect("it was just worked out").3;
        title(ui, &format!("{} wants {}", o.client, wish(&o)));
        grey(ui, format!("{}. In business for {} years. Waits for your answer until {}.", o.address, o.age, self.day_name(o.until * MONTH)));
        ui.label(format!("It pays {} for the building. You have {} to finish it.", money(o.cost), months(o.days + r.work.spare_days)));
        ui.add_space(4.0);
        let mut sign = None;
        egui::Grid::new("contracts").num_columns(4).striped(true).min_col_width(150.0).max_col_width(182.0).spacing([12.0, 7.0]).show(ui, |ui| {
            let terms = Contract::ALL.map(|c| o.has(r, c).then(|| (o.terms(r, c), odds.iter().find(|x| x.0 == c).map(|x| x.1).unwrap_or_default())));
            ui.label("");
            for c in Contract::ALL {
                ui.vertical(|ui| {
                    ui.label(RichText::new(c.name()).strong()).on_hover_text(about(c));
                });
            }
            ui.end_row();
            let none = |ui: &mut egui::Ui| grey(ui, "\u{2013}");
            type Cell<'a> = &'a dyn Fn(Contract, &life_towers::site::jobs::Terms, &JobOdds) -> Option<(String, Color32)>;
            let plain = |text: String| Some((text, Color32::BLACK));
            let rows: [(&str, Cell); 8] = [
                ("You pay for the land", &|_, t, _| if t.cash > 0 { plain(money(t.cash)) } else { None }),
                ("Fee for building", &|_, t, _| plain(money(t.fee))),
                ("Your people cost", &|_, t, _| plain(money(t.staff))),
                ("Then a year, about", &|c, t, _| plain(if c == Contract::Manage { format!("{} after costs", money(t.yearly - t.yearly_staff)) } else { money(t.yearly) })),
                ("For how long", &|c, t, _| plain(match c {
                    Contract::Manage => format!("{} years, then as long as they want you", t.years),
                    Contract::Share => format!("about {} years, until they sell", t.years),
                    Contract::Land => format!("{} years or more", t.years),
                })),
                ("At the end", &|c, t, _| match c {
                    Contract::Manage => None,
                    Contract::Share => plain(format!("about {} of the price", money(t.at_sale))),
                    Contract::Land => plain("the building is yours too".into()),
                }),
                ("You usually make, after tax", &|_, _, x| plain(format!("{} in {}", money(x.typical), years((x.years.round() as u32).max(1) * 365)))),
                ("It loses you money", &|_, _, x| Some((tried(x.lost), if x.lost >= 25 { WARN } else { Color32::BLACK }))),
            ];
            for (name, cell) in rows {
                grey(ui, name);
                for (c, t) in Contract::ALL.into_iter().zip(&terms) {
                    match t.as_ref().and_then(|(t, x)| cell(c, t, x)) {
                        Some((text, color)) => drop(ui.add(egui::Label::new(RichText::new(text).color(color)).wrap())),
                        None => none(ui),
                    }
                }
                ui.end_row();
            }
            ui.label("");
            for c in Contract::ALL {
                ui.vertical(|ui| match self.holding.can_sign(&self.village, &o, c) {
                    Ok(()) => {
                        if ui.add(main(&format!("Sign: {}", c.name().to_lowercase()))).clicked() {
                            sign = Some(c);
                        }
                    }
                    Err(Refusal::NotNow) => note(ui, "They build for their own use, so there is no profit to share."),
                    Err(Refusal::Short { .. }) => {
                        ui.label(RichText::new(format!("Not yet: you have {}.", money(self.village.venture.balance(Account::Holding)))).color(WARN));
                    }
                    Err(_) => {}
                });
            }
            ui.end_row();
        });
        if let Err(no @ (Refusal::TooBig { .. } | Refusal::Gone)) = self.holding.can_sign(&self.village, &o, Contract::Manage) {
            ui.label(RichText::new(format!("Not yet: {no}.")).color(WARN));
        }
        ui.add_space(4.0);
        self.time_left(ui, true);
        if let Some((_, x)) = odds.first() {
            explain(ui, format!("The game has played each contract 100 times, with other luck and other turns of the economy, for up to 15 years after opening. The building was late {}, and the company closed down before it was finished {}. In the best 10 of 100 you make {} or more by looking after it, and in the worst 10 you {}.", tried(x.late), tried(x.closed), money(x.good), if x.bad < 0 { format!("lose {} or more", money(-x.bad)) } else { format!("make {} or less", money(x.bad)) }));
        }
        if let Some(c) = sign {
            match self.holding.sign(&mut self.village, &o, c) {
                Ok(number) => {
                    let job = &self.holding.jobs.all[number as usize];
                    self.status = format!("You build for {}. Promised by {}.", job.offer.client, self.day_name(job.promised));
                    self.work.pick = Some(Pick::Job(number));
                }
                Err(e) => self.status = format!("Not done: {e}."),
            }
        }
    }

    fn job_page(&mut self, ui: &mut egui::Ui, number: u32) {
        let Some(j) = self.holding.jobs.all.get(number as usize) else { return };
        let (r, today) = (self.holding.jobs.rules, self.today_is());
        title(ui, &format!("{}: {}", j.offer.client, wish(&j.offer)));
        grey(ui, format!("{}. Contract: {}.", j.offer.address, j.contract.name().to_lowercase()));
        if j.said.0 > j.signed {
            ui.label(format!("{}: {}", self.day_name(j.said.0), j.said.1));
        }
        ui.add_space(4.0);
        enum Do {
            Hurry,
            Helper(bool),
            Stop,
            Sell,
        }
        let mut act = None;
        match j.step {
            Step::Building => {
                let ready = j.ready(today);
                let (over, late) = j.lost(r, ready);
                meter(ui, j.progress(), GREEN, format!("{:.0}% built", 100.0 * j.progress()));
                table(ui, "job", [
                    ("Ready", self.day_name(ready).to_string()),
                    ("Promised by", format!("{}, {}", self.day_name(j.promised), if ready > j.promised { format!("{} late", years(ready - j.promised)) } else { format!("{} to spare", years(j.promised - ready)) })),
                    ("Extra costs so far", format!("{}, and {} was set aside", money(j.extra), money(j.offer.spare))),
                    ("Your fee", format!("{} of {} paid", money(j.paid), money(j.fee(r)))),
                ]);
                if over + late > 0 {
                    ui.label(RichText::new(format!("As things stand you lose {} of your fee: {} for extra costs and {} for being late.", money(over + late), money(over), money(late))).color(WARN));
                }
                if j.behind > 0 {
                    ui.label(RichText::new(format!("You owe your people {}. They stop working after {} without pay.", money(j.behind), months(r.work.patience))).color(RED));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if let Some((price, days)) = j.overtime(r) {
                        let b = egui::Button::new(format!("Pay {} for overtime", money(price)));
                        if ui.add_enabled(self.village.venture.balance(Account::Holding) >= price, b).on_hover_text(format!("Wins back {days} days.")).clicked() {
                            act = Some(Do::Hurry);
                        }
                    }
                    if j.helper {
                        if ui.button("Run it yourself again").on_hover_text("They keep the pay for the month that has begun.").clicked() {
                            act = Some(Do::Helper(false));
                        }
                    } else if ui.button(format!("Pay somebody {} a month to run it", money(j.helper_costs(r)))).on_hover_text("It takes none of your time from now on. The first month is due today.").clicked() {
                        act = Some(Do::Helper(true));
                    }
                });
                self.time_left(ui, false);
            }
            Step::Open | Step::Empty => {
                let mut rows = Vec::new();
                if j.step == Step::Open && j.client != j.offer.client {
                    rows.push(("In the building now", j.client.clone()));
                }
                if j.step == Step::Open {
                    let year = money(j.yearly(r));
                    rows.push(match j.contract {
                        Contract::Manage => ("You get", format!("{year} a year after costs")),
                        Contract::Share => ("Your share, at this rent", format!("{year} a year")),
                        Contract::Land if j.yours => ("Rent for your building", format!("{year} a year")),
                        Contract::Land => ("Rent for your land", format!("{year} a year")),
                    });
                    rows.push((j.coming(r), self.day_name(j.next).to_string()));
                } else {
                    rows.push(("In the building now", "Nobody".to_owned()));
                }
                table(ui, "job", rows);
                ui.add_space(4.0);
                if j.step == Step::Open && j.contract == Contract::Manage {
                    ui.label(format!("It takes {:.0}% of the time that a place of your own does.", 100.0 * r.manage.time));
                    if ui.button("Stop looking after it").clicked() {
                        act = Some(Do::Stop);
                    }
                }
                if let Some(price) = self.holding.job_price(&self.village, number) {
                    let what = match j.contract {
                        Contract::Land if j.yours => "the land and the building",
                        Contract::Land => "the land",
                        _ => "your share",
                    };
                    if ui.add_enabled(price > 0, egui::Button::new(format!("Sell {what} for {}", money(price)))).on_disabled_hover_text("Nobody would pay for it today.").clicked() {
                        act = Some(Do::Sell);
                    }
                }
            }
            Step::Over => {}
        }
        ui.add_space(4.0);
        let land = land_of(j);
        let but = if land > 0 { format!(", without the {} that the land cost", money(land)) } else { String::new() };
        ui.label(format!("It has {} so far, before tax{but}.", made(j.made + land)));
        let result = match act {
            None => return,
            Some(Do::Hurry) => self.holding.hurry(&mut self.village, number),
            Some(Do::Helper(helper)) => self.holding.hand_to_helper(&mut self.village, number, helper),
            Some(Do::Stop) => self.holding.stop_managing(&mut self.village, number),
            Some(Do::Sell) => self.holding.sell_job(&mut self.village, number).map(drop),
        };
        if let Err(e) = result {
            self.status = format!("Not done: {e}.");
        }
        // That may have been the last thing to run.
        self.running &= !self.over();
    }
}

/// What the player paid for land that is still theirs.
fn land_of(j: &Job) -> Money {
    if j.contract == Contract::Land && j.runs() { j.offer.land } else { 0 }
}

fn made(m: Money) -> String {
    if m < 0 { format!("cost you {}", money(-m)) } else { format!("made you {}", money(m)) }
}

/// 1.25 as "1.25" and 2.0 as "2".
pub fn tidy(n: f64) -> String {
    let text = format!("{n:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use life_towers::site::Stage;

    use super::super::Options;
    use super::*;

    fn window(options: Options) -> Harness<'static, Real> {
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), Real::new(options));
        h.run_steps(3);
        h
    }

    fn press(h: &mut Harness<'static, Real>, label: &str) {
        h.get_by(|n| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.contains(label))).click();
        h.run_steps(4);
    }

    /// Let days pass until something is so.
    fn until(h: &mut Harness<'static, Real>, most: u32, done: impl Fn(&Real) -> bool) {
        for _ in 0..most {
            if done(h.state()) {
                h.run_steps(3);
                return;
            }
            h.state_mut().step_once();
        }
        panic!("it never happened");
    }

    /// From the list of projects to a finished building and years of money from it, with each contract.
    #[test]
    fn a_player_can_build_for_somebody_and_be_paid_for_years() {
        for (contract, button) in [(Contract::Manage, "Sign: look after it"), (Contract::Share, "Sign: share the profit"), (Contract::Land, "Sign: keep the land")] {
            let mut h = window(Options { seed: Some(5), ..Default::default() });
            until(&mut h, 40 * MONTH, |r| r.work.offers.iter().any(|o| r.holding.can_sign(&r.village, o, contract).is_ok()));
            press(&mut h, "Your projects");
            h.get_by_label("Work for other companies");
            let many = h.state().work.offers.len();
            press(&mut h, if many == 1 { "1 company needs a building" } else { "companies need a building" });
            h.get_by_label("They pay, you build");
            assert!(h.state().work.open && !h.state().listing);
            let real = h.state();
            let offer = real.work.offers.iter().find(|o| real.holding.can_sign(&real.village, o, contract).is_ok()).unwrap().clone();
            press(&mut h, &offer.client);
            h.get_by_label_contains("The game has played each contract 100 times");
            press(&mut h, button);
            let real = h.state();
            assert_eq!((real.work.pick.clone(), real.holding.jobs.all[0].contract), (Some(Pick::Job(0)), contract));
            h.get_by_label("0% built");
            press(&mut h, "a month to run it");
            assert!(h.state().holding.jobs.all[0].helper);
            press(&mut h, "Run it yourself again");
            until(&mut h, 60 * MONTH, |r| r.holding.jobs.all[0].step != Step::Building);
            h.run_steps(3);
            let real = h.state();
            assert_eq!(real.holding.imbalance(&real.village), 0);
            if real.holding.jobs.all[0].step == Step::Open {
                assert!(h.query_all_by_label_contains("The building is finished").next().is_some());
                match contract {
                    Contract::Manage => press(&mut h, "Stop looking after it"),
                    _ => press(&mut h, "Sell "),
                }
                assert!(!h.state().holding.jobs.all[0].runs());
                h.get_by_label("Over");
            }
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            assert!(!h.state().work.open);
        }
    }

    /// Everything on the page has to fit between the top and the dock, also in a small window.
    #[test]
    fn the_page_stays_clear_of_the_dock() {
        for size in [[1560.0, 960.0], [1100.0, 640.0]] {
            let mut real = Real::new(Options { seed: Some(5), work: true, warmup: 400, ..Default::default() });
            while real.work.offers.is_empty() {
                real.step_once();
                real.look_for_work();
            }
            let o = &real.work.offers[0];
            real.work.pick = Some(Pick::Offer(o.city.clone(), o.month));
            let mut h = Harness::builder().with_size(size).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
            h.run_steps(5);
            let page = h.ctx.memory(|m| m.area_rect("work")).expect("the page is open");
            let free = egui::Rect::from_min_max(egui::pos2(0.0, TOP - 8.0), egui::pos2(size[0], size[1] - DOCK + 24.0));
            assert!(free.contains_rect(page), "{size:?}: {page:?}");
        }
    }

    /// The list only looks at what is new each month, and that must come to the same.
    #[test]
    fn the_list_of_offers_misses_nothing() {
        let mut real = Real::new(Options { seed: Some(9), ..Default::default() });
        real.holding.open(&real.village, "leland-nc", Vec::new);
        let mut most = 0;
        for month in 0..48 {
            (0..MONTH).for_each(|_| real.step_once());
            real.look_for_work();
            let all: Vec<Offer> = real.holding.open_cities().flat_map(|c| real.holding.job_offers(&real.village, c)).collect();
            assert_eq!(real.work.offers, all, "month {month}");
            most = most.max(all.len());
        }
        assert!(most > 1);
    }

    #[test]
    fn an_offer_is_told_once_and_does_not_stop_the_clock() {
        let mut real = Real::new(Options { seed: Some(5), small: true, ..Default::default() });
        let mut told = Vec::new();
        for _ in 0..60 * MONTH {
            real.running = true;
            real.step_once();
            if real.status.contains("would pay you to build it") && told.last() != Some(&real.status) {
                assert!(real.running);
                told.push(real.status.clone());
            }
        }
        let mut once = told.clone();
        once.sort();
        once.dedup();
        assert!(told.len() > 2 && once.len() == told.len(), "{told:?}");
    }

    /// Somebody who has lost everything can still work for others.
    #[test]
    fn the_game_goes_on_while_a_job_runs() {
        let mut h = window(Options { seed: Some(5), small: true, until: Some("open".into()), ..Default::default() });
        h.state_mut().village.sell().unwrap();
        h.run_steps(3);
        assert!(h.state().village.venture.stage == Stage::Sold && h.state().over());
        h.state_mut().work.open = true;
        h.state_mut().work.pick = None;
        h.run_steps(3);
        while !h.state().can_work() {
            press(&mut h, "Wait for work");
        }
        let real = h.state();
        let offer = real.work.offers.iter().find(|o| real.holding.can_sign(&real.village, o, Contract::Manage).is_ok()).unwrap().clone();
        press(&mut h, &offer.client);
        press(&mut h, "Sign: look after it");
        assert!(!h.state().over());
        // When it ends by hand, so does time.
        until(&mut h, 60 * MONTH, |r| r.holding.jobs.all[0].step != Step::Building);
        if h.state().holding.jobs.all[0].step == Step::Open {
            h.state_mut().running = true;
            press(&mut h, "Stop looking after it");
            assert!(h.state().over() && !h.state().running);
        }
    }

    #[test]
    fn the_list_of_projects_opens_over_the_page() {
        let mut h = window(Options { seed: Some(5), work: true, ..Default::default() });
        assert!(h.state().work.open);
        press(&mut h, "Your projects");
        assert!(h.state().listing);
        h.get_by_label("Your record");
    }

    /// The city map shows who needs a building, and a click on it opens the page.
    #[test]
    fn the_city_map_shows_jobs() {
        let mut h = window(Options { seed: Some(5), city: true, ..Default::default() });
        until(&mut h, 40 * MONTH, |r| r.work.offers.iter().any(|o| r.holding.can_sign(&r.village, o, Contract::Manage).is_ok()));
        h.state_mut().look_for_work();
        h.run_steps(3);
        let o = h.state().work.offers[0].clone();
        h.state_mut().town.asked = Some(Pick::Offer(o.city.clone(), o.month));
        h.run_steps(4);
        assert!(h.state().work.open && !h.state().town.open);
        h.get_by_label(&format!("{} wants {}", o.client, wish(&o)));
    }
}
