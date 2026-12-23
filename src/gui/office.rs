//! The property desk: the selected office, its lease and its tenant, the floor it is on, the
//! bank, and what is for sale.

use bevy_egui::egui::{self, Sense, vec2};
use life_towers::evolve::{NUM_TRAITS, TRAIT_NAMES, TRAIT_RANGE};
use life_towers::property::FITS;
use life_towers::{ActionError, Fit, Money, NUM_SECTORS, Owner, Sector, TowerWorld, Traits, business_name, cents, credits};

use super::Game;
use super::letting;
use super::map::bays_text;
use super::theme::{self, compact, thousands};

pub fn money(m: Money) -> String {
    thousands(credits(m))
}

pub fn place(world: &TowerWorld, idx: usize) -> String {
    let (t, f, x) = world.coords(idx);
    let bays = world.bays_of(idx);
    let suites = if bays > 1 { format!("suites {} to {}", x + 1, x + bays) } else { format!("suite {}", x + 1) };
    format!("Tower {}, {}, {suites}", t + 1, floor_name(f))
}

pub fn floor_name(f: usize) -> String {
    if f == 0 { "lobby".to_owned() } else { format!("floor {f}") }
}

/// "3 years", "18 months", "40 days".
pub fn years(days: u32) -> String {
    match days {
        0 => "no time".to_owned(),
        1 => "1 day".to_owned(),
        d if d < 60 => format!("{d} days"),
        d if d < 700 => format!("{:.0} months", d as f32 / 30.4),
        d if d % 365 == 0 => format!("{} years", d / 365),
        d => format!("{:.1} years", d as f32 / 365.0),
    }
}

/// "Thrifty, bold, skilled": only the first word keeps its capital.
pub fn in_words(names: &[&str]) -> String {
    let mut out = names.join(", ").to_lowercase();
    if let Some(first) = out.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    out
}

fn times(n: u32) -> String {
    match n {
        1 => "once".to_owned(),
        2 => "twice".to_owned(),
        n => format!("{n} times"),
    }
}

/// A line of businesses shares a name that starts like its founder's.
pub fn family_name(family: u64) -> String {
    const PLACES: [&str; 16] = ["Hill", "Ford", "Wood", "Field", "Stone", "Brook", "Vale", "Ridge", "Marsh", "Wells", "Gate", "Lake", "Moor", "Bridge", "Bay", "Grove"];
    let founder = business_name(family, Sector::RetailLobby);
    let place = PLACES[(family.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 60) as usize];
    format!("{} {place} family", founder.split(' ').next().unwrap_or("Unknown"))
}

/// The last thing a business changed about itself, in words.
pub fn lesson_text(world: &TowerWorld, i: usize) -> Option<String> {
    let line = &world.pop.lineage[i];
    let l = line.last?;
    let (_, high, low) = TRAIT_NAMES[l.what as usize];
    let way = if l.raised { high } else { low };
    let ago = world.tick.saturating_sub(l.day);
    let from = match l.from {
        Some(uid) => match world.firm_by_uid(uid) {
            Some(j) => format!("copied from {}", business_name(uid, world.pop.sector[j])),
            None => "copied from a business that has since gone".to_owned(),
        },
        None => "tried out of desperation".to_owned(),
    };
    let ago = match ago {
        0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        n => format!("{n} days ago"),
    };
    let state = if line.trial.is_some() { ", still on trial" } else { "" };
    Some(format!("Last change: more \"{}\", {from} {ago}{state}.", way.to_lowercase()))
}

/// Customers within reach of an office that nobody serves, per trade, measured in businesses
/// of the size they open with.
pub fn demand_scores(world: &TowerWorld, idx: usize) -> [f32; NUM_SECTORS] {
    let idx = world.anchor_of(idx);
    let (t, _, _) = world.coords(idx);
    let c = &world.cfg.sectors;
    std::array::from_fn(|s| {
        let j = idx * NUM_SECTORS + s;
        let local = (world.sector_demand[j] - world.sector_supply[j] - world.planned_supply[j]).max(0.0);
        let remote = (world.remote_demand[t][s] - world.remote_reach[t][s] - world.remote_planned[t][s]).max(0.0);
        (local + remote) / (c.output_per_head[s] * c.startup_headcount[s] as f32)
    })
}

/// Rent a floor's tenants run up per day, less its upkeep.
fn floor_income(world: &TowerWorld, slot: usize) -> f64 {
    let suites = slot * world.suites_per_floor..(slot + 1) * world.suites_per_floor;
    let rent: f64 = suites.filter(|&v| world.business_at(v).is_some()).map(|v| world.rent_at(v) as f64).sum();
    rent - world.cfg.finance.maintenance_per_suite * world.floor_built[slot] as f64
}

pub fn note(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).color(theme::TEXT_SECONDARY).small());
}

fn row(ui: &mut egui::Ui, key: &str, value: String) {
    ui.label(egui::RichText::new(key).color(theme::TEXT_SECONDARY));
    ui.label(value);
    ui.end_row();
}

/// A button with a price, greyed out when the player cannot afford it.
fn priced(ui: &mut egui::Ui, world: &TowerWorld, label: &str, cost: Money, tip: &str) -> bool {
    let afford = world.sandbox || world.ledger.player >= cost;
    ui.add_enabled(afford, egui::Button::new(format!("{label}: {}", money(cost))))
        .on_hover_text(tip)
        .on_disabled_hover_text(format!("You have {}.", money(world.ledger.player)))
        .clicked()
}

pub fn show(ui: &mut egui::Ui, game: &mut Game) {
    let mut done: Option<Result<String, ActionError>> = None;
    match game.view.selected {
        Some(idx) if idx < game.world.total_suites() => selected(ui, game, idx, &mut done),
        _ => note(ui, "Click an office to buy its floor, fit it out or set its rent."),
    }
    if let Some(result) = done {
        game.report(result);
    }
}

fn selected(ui: &mut egui::Ui, game: &mut Game, idx: usize, done: &mut Option<Result<String, ActionError>>) {
    let world = &mut game.world;
    let slot = world.floor_slot(idx);
    let (t, f, _) = world.coords(idx);
    ui.strong(place(world, idx));

    if !world.suite_built[idx] {
        note(ui, "Not built yet.");
        match world.can_build(idx) {
            Ok(()) => {
                let first = slot * world.suites_per_floor;
                let cost: Money = (first..first + world.suites_per_floor).filter(|&v| world.can_build(v).is_ok()).map(|v| world.build_cost(v)).sum();
                if priced(ui, world, "Build this floor", cost, "The floor is yours. Tenants can move in once the builders leave.") {
                    *done = Some(world.build_floor(t, f).map(|n| format!("Building {n} suites on {} of tower {}.", floor_name(f), t + 1)));
                }
            }
            Err(e) => note(ui, format!("Cannot build here: {e}.")),
        }
        return;
    }

    // ---- the floor
    let mine = world.is_mine(idx);
    let (built, let_out) = (world.floor_built[slot] as usize, world.floor_occupied[slot] as usize);
    let income = floor_income(world, slot);
    let price = if mine { world.sell_price(slot) } else { world.buy_price(slot) };
    egui::Grid::new("floor").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
        row(ui, "Owner", if mine { "You" } else { "Another landlord" }.to_owned());
        row(ui, "Floor let", format!("{let_out} of {built} suites"));
        row(ui, "Rent less upkeep", format!("{income:.0} a day"));
        row(ui, "Yield", format!("{:.1}% a year at today's price", 36_500.0 * income / credits(price).max(1.0)));
    });
    let floor = format!("{} of tower {}", floor_name(f), t + 1);
    if mine {
        if ui.button(format!("Sell floor for {}", money(price))).on_hover_text("After the agent's fee. Part of it may go to the bank.").clicked() {
            *done = Some(world.sell_floor(slot).map(|p| format!("Sold {floor} for {}.", money(p))));
        }
    } else {
        ui.horizontal(|ui| {
            if priced(ui, world, "Buy floor", price, "Includes the agent's fee. Everything on the floor becomes yours, tenants and all.") {
                *done = Some(world.buy_floor(slot).map(|p| format!("Bought {floor} for {}.", money(p))));
            }
            let short = price - world.ledger.player;
            if short > 0 && !world.sandbox && short <= world.credit_left() {
                if ui.button(format!("Borrow {} and buy", money(short))).on_hover_text("Leaves you with no cash for upkeep and interest.").clicked() {
                    *done = Some(world.borrow(short).and_then(|_| world.buy_floor(slot)).map(|p| format!("Bought {floor} for {} with a loan.", money(p))));
                }
            }
        });
    }

    // ---- the office
    ui.separator();
    let at = world.anchor_of(idx);
    let bays = world.bays_of(at);
    let controls = world.controls(at);
    egui::Grid::new("office").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
        row(ui, "Size", format!("{}, room for {} people", bays_text(bays), world.room(at)));
        row(ui, "Fit-out", world.property.fit[at].name().to_owned());
        row(ui, "Condition", format!("{:.0}%", 100.0 * world.property.condition[at]));
        row(ui, "Rent asked", format!("{:.1} a day (going rate {:.1})", world.office_rent(at), world.market_rent(at) * bays as f32));
    });
    if let Some(i) = world.business_at(at) {
        tenant(ui, world, i);
    }
    if controls {
        letting::renewal_for(ui, world, at, done);
    }
    if world.workspace_at(at).is_some() {
        workspace(ui, world, at, done);
    }
    if world.lettable(at) {
        let mut wanted: Vec<(usize, f32)> = demand_scores(world, at).into_iter().enumerate().collect();
        wanted.sort_by(|a, b| b.1.total_cmp(&a.1));
        let names: Vec<String> = wanted[..3].iter().map(|&(s, score)| format!("{} ({score:.1})", Sector::from_idx(s).name())).collect();
        if wanted[0].1 < 0.05 {
            note(ui, "No trade is short of space here right now. A firm outgrowing its office may still move in.");
        } else {
            note(ui, format!("Most wanted here: {}. The figure is how many new businesses the unserved customers could keep busy.", names.join(", ")));
        }
    }
    if !controls {
        if let Ok(rent) = world.head_rent(at) {
            ui.add_space(4.0);
            let first = rent * 30;
            let tip = format!(
                "Take a {:.0} year lease on this office alone, at {:.1} a day, and sublet it or run a workspace in it. The first month is due now.",
                world.cfg.lease.head_term_years,
                credits(rent)
            );
            if priced(ui, world, "Rent this office", first, &tip) {
                *done = Some(world.rent_office(at).map(|r| format!("The office is yours to let, for {:.1} a day.", credits(r))));
            }
        }
        return;
    }
    if let Some(head) = world.head_lease(at).copied() {
        ui.add_space(4.0);
        let left = if head.days_left == 0 { "you can leave any day".to_owned() } else { format!("{} to go", years(head.days_left)) };
        note(ui, format!("You rent this office for {:.1} a day; {left}.", credits(head.rent)));
        if priced(ui, world, "Hand it back", world.hand_back_fee(at), "Any tenant stays and pays the floor's owner instead.") {
            *done = Some(world.hand_back(at).map(|_| "You handed the office back.".to_owned()));
        }
    }
    if world.lettable(at) {
        ui.add_space(4.0);
        letting::applicants_for(ui, world, at, done);
    }

    let mut ask = world.property.ask[at];
    let shared = world.is_shared(at);
    if !shared && ui.add(egui::Slider::new(&mut ask, 0.5..=2.0).text("x going rate").fixed_decimals(2)).on_hover_text("What you ask of the next tenant. A sitting tenant pays what their lease says.").changed() {
        if let Err(e) = world.set_ask(at, ask) {
            *done = Some(Err(e));
        }
    }
    if !shared && mine && ui.small_button("Use this rent for the whole floor").clicked() {
        let first = slot * world.suites_per_floor;
        *done = Some((first..first + built).try_for_each(|v| world.set_ask(v, ask)).map(|()| format!("Every office on {floor} now asks {ask:.2}x the going rate.")));
    }

    if world.property.works[at] > 0 {
        note(ui, format!("Builders are in for another {} days.", world.property.works[at]));
        return;
    }
    if world.business_at(at).is_some() {
        note(ui, "Building work has to wait until the office is empty.");
        let cost = world.eviction_cost(at);
        if priced(ui, world, "Buy the tenant out", cost, "You pay for their move, and a fee if the lease still has time to run. The business closes.") {
            *done = Some(world.evict(at).map(|()| "The tenant has left.".to_owned()));
        }
        return;
    }

    let cost = world.renovate_cost(at);
    if world.property.condition[at] <= 0.98 && priced(ui, world, "Renovate", cost, "Good as new: higher rent, and tenants get more done.") {
        *done = Some(world.renovate(at).map(|c| format!("Renovating for {}.", money(c))));
    }
    ui.horizontal(|ui| {
        if let Ok((_, right)) = world.can_combine(at) {
            let cost = world.wall_cost(bays + world.bays_of(right));
            if priced(ui, world, "Join with next", cost, "Knock through to the empty office on the right, for bigger tenants.") {
                *done = Some(world.combine(at).map(|_| "Knocking the two offices into one.".to_owned()));
            }
        }
        if bays > 1 && priced(ui, world, "Split up", world.wall_cost(bays), "Put the walls back.") {
            *done = Some(world.split(at).map(|_| "Splitting the office up.".to_owned()));
        }
    });
    ui.label("Fit out for");
    for fit in FITS {
        if world.property.fit[at] == fit {
            continue;
        }
        let (label, tip) = match fit {
            Fit::Shell => ("Strip back".to_owned(), "Plain space: serves anyone, suits nobody.".to_owned()),
            Fit::Shared => ("Shared workspace".to_owned(), "Rent out desks by the day instead of leasing the office.".to_owned()),
            Fit::For(s) => {
                let (lo, hi) = (world.cfg.property.size_min[s.idx()], world.cfg.property.size_max[s.idx()]);
                let size = if lo == hi { format!("{lo}") } else { format!("{lo} to {hi}") };
                (s.name().to_owned(), format!("{}. Happiest in {size} bays. Other trades do worse here.", fit.name()))
            }
        };
        if priced(ui, world, &label, world.fit_cost(at, fit), &tip) {
            *done = Some(world.fit_out(at, fit).map(|c| format!("Fitting out as: {}, for {}.", fit.name().to_lowercase(), money(c))));
        }
    }
}

/// Who the tenant is, what the lease says and how they run things.
fn tenant(ui: &mut egui::Ui, world: &TowerWorld, i: usize) {
    let p = &world.pop;
    let l = &p.lease[i];
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (r, painter) = ui.allocate_painter(vec2(12.0, 12.0), Sense::hover());
        painter.rect_filled(r.rect, 2.0, theme::SECTOR_COLORS[p.sector[i].idx()]);
        ui.strong(business_name(p.uid[i], p.sector[i]));
    });
    note(ui, format!("{}, {}", p.sector[i].name(), world.health(i).name().to_lowercase()));
    egui::Grid::new("lease").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
        row(ui, "Rent paid", format!("{:.1} a day{}", credits(l.rent), if p.lease_days[i] < l.free_until { " (rent-free for now)" } else { "" }));
        row(ui, "Lease", if l.rolling { "Month to month".to_owned() } else { format!("{} left, up {:.0}% a year", years(world.lease_left(i)), 100.0 * l.rise) });
        row(ui, "Deposit held", money(l.deposit));
        row(ui, "To leave today", if world.break_fee(i) > 0 { format!("costs them {}", money(world.break_fee(i))) } else { "costs them nothing".to_owned() });
        row(ui, "Savings", format!("{:.0} days of costs", p.runway_days(i).max(0.0)));
        row(ui, "Profit", format!("{:+.0} a day", p.profit_avg[i]));
    });
    traits(ui, &p.traits(i));
    let line = &p.lineage[i];
    let born = match line.parent {
        Some(uid) => match world.firm_by_uid(uid) {
            Some(j) => format!("founded by someone from {}", business_name(uid, p.sector[j])),
            None => "founded by someone from a business that has gone".to_owned(),
        },
        None => "started from scratch".to_owned(),
    };
    let changes = match (line.lessons, line.undone) {
        (0, _) => "It has never changed its ways.".to_owned(),
        (n, 0) => format!("It has changed its ways {}.", times(n)),
        (n, u) => format!("It has changed its ways {} and thought better of it {}.", times(n), times(u)),
    };
    note(ui, format!("{}, generation {}, {born}. {changes}", family_name(line.family), line.generation + 1));
    if let Some(text) = lesson_text(world, i) {
        note(ui, text);
    }
}

/// Six scales, each with a mark where an ordinary business would be.
fn traits(ui: &mut egui::Ui, t: &Traits) {
    let (values, usual) = (t.to_array(), Traits::BASELINE.to_array());
    egui::Grid::new("traits").num_columns(2).spacing([12.0, 1.0]).show(ui, |ui| {
        for k in 0..NUM_TRAITS {
            let (name, high, low) = TRAIT_NAMES[k];
            let (lo, hi) = TRAIT_RANGE[k];
            let along = |v: f32| ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
            ui.label(egui::RichText::new(name).color(theme::TEXT_SECONDARY));
            let (r, painter) = ui.allocate_painter(vec2(150.0, 14.0), Sense::hover());
            let bar = r.rect.shrink2(vec2(5.0, 5.5));
            painter.rect_filled(bar, 1.5, theme::VACANT);
            let x = bar.left() + bar.width() * along(usual[k]);
            painter.line_segment([egui::pos2(x, bar.top() - 3.0), egui::pos2(x, bar.bottom() + 3.0)], egui::Stroke::new(1.0, theme::TEXT_SECONDARY));
            painter.circle_filled(egui::pos2(bar.left() + bar.width() * along(values[k]), bar.center().y), 4.0, theme::SERIES_A);
            r.on_hover_text(format!("Left: {}. Right: {}. The line is an ordinary business.", low.to_lowercase(), high.to_lowercase()));
            ui.end_row();
        }
    });
}

/// Desks by the day.
fn workspace(ui: &mut egui::Ui, world: &mut TowerWorld, at: usize, done: &mut Option<Result<String, ActionError>>) {
    let Some(w) = world.workspace_at(at).copied() else { return };
    ui.add_space(6.0);
    ui.strong("Shared workspace");
    egui::Grid::new("workspace").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
        row(ui, "In today", format!("{} of {} desks", w.guests, world.desks(at)));
        row(ui, "Profit", format!("{:+.0} a day on average", w.profit_avg));
        row(ui, "Open for", format!("{} days", w.days_open));
        row(ui, "Freelancers about", thousands(world.freelancers() as f64));
    });
    let mut price = w.price;
    if world.controls(at) && ui.add(egui::Slider::new(&mut price, 1.0..=20.0).text("a desk for the day").fixed_decimals(1)).changed() {
        if let Err(e) = world.set_desk_price(at, price) {
            *done = Some(Err(e));
        }
    }
    note(ui, "It takes months to become known. More people freelance when businesses are laying off, and now and then a regular asks for an office of their own.");
}

pub fn bank(ui: &mut egui::Ui, game: &mut Game) {
    let world = &mut game.world;
    let room = world.credit_left();
    egui::Grid::new("bank").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
        row(ui, "Loan", money(world.ledger.loan));
        row(ui, "Interest", format!("{} a day", money(world.interest_per_day())));
        row(ui, "Could still borrow", money(room));
    });
    ui.add(egui::DragValue::new(&mut game.loan_step).range(1_000.0..=5_000_000.0).speed(1_000.0).prefix("amount "));
    let amount = cents(game.loan_step);
    let mut done = None;
    ui.horizontal(|ui| {
        if ui.add_enabled(room > 0, egui::Button::new("Borrow")).on_disabled_hover_text("The bank lends against property you own.").clicked() {
            done = Some(world.borrow(amount.min(room)).map(|a| format!("Borrowed {}.", money(a))));
        }
        if ui.add_enabled(world.ledger.loan > 0, egui::Button::new("Repay")).clicked() {
            done = Some(Ok(format!("Repaid {}.", money(world.repay(amount)))));
        }
    });
    note(ui, "If your cash runs out, the bank sells your floors at a discount.");
    if let Some(result) = done {
        game.report(result);
    }
}

/// Floors other landlords would sell, best yield first. Clicking one selects it.
pub fn for_sale(ui: &mut egui::Ui, game: &mut Game) {
    let world = &game.world;
    let mut floors: Vec<(f64, usize, Money)> = (0..world.floor_built.len())
        .filter(|&s| world.floor_built[s] > 0 && world.property.floor_owner[s] == Owner::Market)
        .map(|s| {
            let price = world.buy_price(s);
            (36_500.0 * floor_income(world, s) / credits(price).max(1.0), s, price)
        })
        .collect();
    floors.sort_by(|a, b| b.0.total_cmp(&a.0));
    if floors.is_empty() {
        note(ui, "You own every floor in the city.");
    }
    let mut pick = None;
    for (yearly, slot, price) in floors.into_iter().take(6) {
        let label = format!(
            "T{} {}: {}, {:.1}% yield, {:.0}% let",
            slot / world.floors + 1,
            floor_name(slot % world.floors),
            compact(credits(price)),
            yearly,
            100.0 * world.floor_occupied[slot] as f64 / world.floor_built[slot] as f64
        );
        if ui.selectable_label(game.view.selected.is_some_and(|v| world.floor_slot(v) == slot), label).clicked() {
            pick = Some(slot * world.suites_per_floor);
        }
    }
    if let Some(v) = pick {
        game.view.go_to(&game.world, v);
    }
}
