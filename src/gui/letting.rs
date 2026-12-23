//! Letting: who is asking for the player's offices, what each of them offers, and the
//! tenants whose leases are running out.

use bevy_egui::egui::{self, Color32, Sense, vec2};
use life_towers::evolve::describe;
use life_towers::{ActionError, Answer, Applicant, Kind, TowerWorld, business_name, credits};

use super::Game;
use super::office::{family_name, in_words, note, place, years};
use super::theme::{self, thousands};

type Done = Option<Result<String, ActionError>>;

/// A share from 0 to 1 as a short bar with its figure beside it.
fn chance(ui: &mut egui::Ui, label: &str, share: f32) {
    ui.label(egui::RichText::new(label).color(theme::TEXT_SECONDARY));
    let (r, painter) = ui.allocate_painter(vec2(96.0, 14.0), Sense::hover());
    let bar = r.rect.shrink2(vec2(0.0, 3.0));
    painter.rect_filled(bar, 3.0, theme::VACANT);
    painter.rect_filled(bar.with_max_x(bar.left() + bar.width() * share.clamp(0.0, 1.0)), 3.0, theme::SERIES_A);
    ui.label(format!("{:.0}%", 100.0 * share));
    ui.end_row();
}

/// One applicant: their offer, what to expect of them, and the player's three answers.
fn card(ui: &mut egui::Ui, world: &mut TowerWorld, a: &Applicant, favourite: bool, done: &mut Done) {
    let k = a.sector.idx();
    egui::Frame::new().fill(Color32::from_gray(0x22)).stroke(egui::Stroke::new(1.0, theme::VACANT)).corner_radius(5.0).inner_margin(9.0).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, painter) = ui.allocate_painter(vec2(12.0, 12.0), Sense::hover());
            painter.rect_filled(r.rect, 2.0, theme::SECTOR_COLORS[k]);
            ui.strong(business_name(a.uid, a.sector));
            if favourite {
                ui.label(egui::RichText::new("best bet").small().color(theme::MINE)).on_hover_text("The most rent over the lease, weighed by the chance that they are still here to pay it.");
            }
        });
        note(ui, format!("{}, {}, {} staff", a.sector.name(), a.kind.name().to_lowercase(), a.staff));

        let going = credits(world.going_rent(a.office as usize));
        let rent = credits(a.terms.rent);
        ui.label(egui::RichText::new(format!("{rent:.1} a day for {}", years(a.terms.days))).size(15.0))
            .on_hover_text(format!("The rent goes up by {:.0}% a year. They pay a deposit of {} on signing.", 100.0 * a.terms.rise, thousands(credits(world.deposit(&a.terms)))));
        let mut offer = format!("{:+.0}% against the going rate", 100.0 * (rent / going.max(0.01) - 1.0));
        if a.terms.free_days > 0 {
            offer += &format!(", first {} days free", a.terms.free_days);
        }
        note(ui, offer);

        egui::Grid::new(("forecast", a.uid)).num_columns(3).spacing([8.0, 1.0]).show(ui, |ui| match world.applicant_forecast(a).filter(|_| a.kind != Kind::Established) {
            Some(f) => {
                chance(ui, "Here in a year", f.one_year);
                chance(ui, "In three years", f.three_years);
                ui.label(egui::RichText::new("Expected sales").color(theme::TEXT_SECONDARY));
                ui.label(format!("{} a day", thousands(f.sales as f64)));
                ui.end_row();
                ui.label(egui::RichText::new("Expected profit").color(theme::TEXT_SECONDARY));
                ui.label(format!("{:+.0} a day", f.profit));
                ui.end_row();
            }
            None => {
                chance(ui, "Here in a year", world.prospects(a) as f32);
            }
        })
        .response
        .on_hover_text("A forecast by this trade's own network, trained on how thousands of simulated businesses turned out. It is right on average, not every time.");
        note(ui, format!("Savings for {:.0} days without a sale", a.savings_days));
        let ways = describe(&a.traits);
        let mut character = if ways.is_empty() { "Ordinary in every way".to_owned() } else { in_words(&ways) };
        if let Some(line) = a.line {
            character += &format!(". {}, generation {}", family_name(line.family), line.generation + 1);
        }
        note(ui, format!("{character}."));

        ui.horizontal(|ui| {
            let name = business_name(a.uid, a.sector);
            if ui.button("Accept").clicked() {
                *done = Some(world.accept(a.uid).map(|()| format!("{name} has signed for {}.", years(a.terms.days))));
            }
            if ui.add_enabled(!a.haggled, egui::Button::new("Ask 10% more")).on_hover_text("They agree, or they walk away.").on_disabled_hover_text("They have already come up once.").clicked() {
                *done = Some(world.haggle(a.uid).map(|agreed| if agreed { format!("{name} agreed to pay more.") } else { format!("{name} walked away.") }));
            }
            if ui.button("Decline").clicked() {
                *done = Some(world.decline(a.uid).map(|()| format!("You turned {name} down.")));
            }
        });
        note(ui, format!("Waiting for an answer for another {}", years(a.days_left)));
    });
    ui.add_space(4.0);
}

/// Everyone who wants the office at `at`, best bet first.
pub fn applicants_for(ui: &mut egui::Ui, world: &mut TowerWorld, at: usize, done: &mut Done) {
    let mut here: Vec<Applicant> = world.applicants.iter().filter(|a| a.office as usize == at).cloned().collect();
    if here.is_empty() {
        note(ui, "Nobody has applied yet. A lower rent or a matching fit-out draws more people.");
        return;
    }
    here.sort_by(|a, b| world.applicant_score(b).total_cmp(&world.applicant_score(a)).then(a.uid.cmp(&b.uid)));
    ui.strong(if here.len() == 1 { "1 applicant".to_owned() } else { format!("{} applicants", here.len()) });
    let several = here.len() > 1;
    for (k, a) in here.iter().enumerate() {
        card(ui, world, a, several && k == 0, done);
    }
}

/// A tenant's proposal for staying on.
pub fn renewal_for(ui: &mut egui::Ui, world: &mut TowerWorld, at: usize, done: &mut Done) {
    let Some(r) = world.renewals.iter().find(|r| r.office as usize == at).cloned() else { return };
    let Some(i) = world.firm_by_uid(r.uid) else { return };
    let name = business_name(r.uid, world.pop.sector[i]);
    let going = world.going_rent(at);
    egui::Frame::new().fill(Color32::from_gray(0x22)).stroke(egui::Stroke::new(1.0, theme::VACANT)).corner_radius(5.0).inner_margin(9.0).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.strong("Lease renewal");
        match r.answer {
            Answer::Agreed => note(ui, format!("Agreed: {:.1} a day for another {}.", credits(r.terms.rent), years(r.terms.days))),
            Answer::Refused => note(ui, "They will leave when the lease runs out."),
            Answer::Pending => {
                ui.label(format!("They offer {:.1} a day for another {}.", credits(r.terms.rent), years(r.terms.days)));
                note(ui, format!("They pay {:.1} now. The going rate is {:.1}.", credits(world.pop.lease[i].rent), credits(going)));
                ui.horizontal(|ui| {
                    if ui.button("Agree").clicked() {
                        *done = Some(world.accept_renewal(r.uid).map(|()| format!("{name} will stay.")));
                    }
                    if ui.add_enabled(going > r.terms.rent, egui::Button::new("Ask the going rate")).on_hover_text("They agree, or they leave when the lease is up.").clicked() {
                        *done = Some(world.counter_renewal(r.uid, going).map(|ok| if ok { format!("{name} will stay at the going rate.") } else { format!("{name} will leave when the lease is up.") }));
                    }
                    if ui.button("Let them go").clicked() {
                        *done = Some(world.refuse_renewal(r.uid).map(|()| format!("{name} will leave when the lease is up.")));
                    }
                });
            }
        }
    });
}

/// Everything waiting for the player's answer, across the city.
pub fn inbox(ui: &mut egui::Ui, game: &mut Game) {
    let agent = "A letting agent decides for me";
    ui.checkbox(&mut game.world.letting_agent, agent)
        .on_hover_text(format!("Takes the best bet for each office, renews at fair rents, and charges {} days' rent for every new tenant.", game.world.cfg.lease.agent_fee_days));
    ui.checkbox(&mut game.pause_for_applicants, "Pause when somebody applies");
    let world = &game.world;
    let mut offices: Vec<(usize, usize)> = Vec::new();
    for a in &world.applicants {
        match offices.iter_mut().find(|o| o.0 == a.office as usize) {
            Some(o) => o.1 += 1,
            None => offices.push((a.office as usize, 1)),
        }
    }
    let renewals: Vec<usize> = world.renewals.iter().filter(|r| r.answer == Answer::Pending).map(|r| r.office as usize).collect();
    let mut pick = None;
    let here = game.view.selected.map(|v| world.anchor_of(v));
    for (office, n) in &offices {
        let who = if *n == 1 { "1 applicant".to_owned() } else { format!("{n} applicants") };
        if ui.selectable_label(here == Some(*office), format!("{who}: {}", place(world, *office))).clicked() {
            pick = Some(*office);
        }
    }
    for office in &renewals {
        if ui.selectable_label(here == Some(*office), format!("Renewal: {}", place(world, *office))).clicked() {
            pick = Some(*office);
        }
    }
    if offices.is_empty() && renewals.is_empty() {
        note(ui, "Nothing needs an answer.");
    }
    if let Some(office) = pick {
        game.view.go_to(&game.world, office);
    }
}
