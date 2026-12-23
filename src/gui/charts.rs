//! Time-series panel. One measure per chart (never two y-scales on one plot), sector
//! colours follow the entity, and every multi-series chart carries a legend.

use std::collections::VecDeque;

use bevy_egui::egui;
use life_towers::evolve::{NUM_TRAITS, TRAIT_NAMES};
use egui_plot::{HoverPosition, Line, Plot, PlotPoints, Span};
use life_towers::history::decimal_year;
use life_towers::{NUM_SECTORS, Phase, Sector, TowerWorld, credits};

use super::theme;

/// One sample every few days, enough for half a century.
const EVERY: u64 = 5;
const CAPACITY: usize = 4000;

#[derive(Clone, Copy)]
struct Sample {
    year: f64,
    demand: [f64; NUM_SECTORS],
    net_worth: f64,
    property: f64,
    loan: f64,
    firms: [f64; NUM_SECTORS],
    employees: f64,
    occupancy: f64,
    rent: f64,
    founded: f64,
    failed: f64,
    venture: f64,
    firm_cash: f64,
    runway: f64,
    wait: f64,
    traits: [f64; NUM_TRAITS],
    generation: f64,
    guests: f64,
}

#[derive(Default)]
pub struct History {
    samples: VecDeque<Sample>,
    founded_avg: f64,
    failed_avg: f64,
    /// Recessions lived through so far, in decimal years.
    recessions: Vec<(f64, f64)>,
}

impl History {
    pub fn clear(&mut self) {
        *self = History::default();
    }

    /// `money` is the player's net worth, property and loans in all cities together.
    pub fn push(&mut self, world: &TowerWorld, [net_worth, property, loan]: [f64; 3]) {
        let s = &world.stats;
        // Per month, averaged over about two months: single days are too spiky to read.
        let k = 1.0 / 60.0;
        self.founded_avg += k * (30.0 * s.births.iter().sum::<u32>() as f64 - self.founded_avg);
        self.failed_avg += k * (30.0 * s.deaths.iter().sum::<u32>() as f64 - self.failed_avg);
        if s.tick % EVERY != 0 {
            return;
        }
        let year = decimal_year(world.cfg.macro_cycle.start_year, s.tick);
        // Only the past is drawn: what comes next is for the player to find out.
        if world.cycle.phase == Phase::Recession {
            match self.recessions.last_mut() {
                Some(last) if year - last.1 < 0.1 => last.1 = year,
                _ => self.recessions.push((year, year)),
            }
        }
        if self.samples.len() == CAPACITY {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample {
            year,
            demand: world.cycle.sectors.map(|m| 100.0 * m as f64),
            net_worth,
            property,
            loan,
            firms: s.firms.map(|f| f as f64),
            employees: s.total_heads() as f64,
            occupancy: 100.0 * s.occupancy() as f64,
            rent: s.mean_rent as f64,
            founded: self.founded_avg,
            failed: self.failed_avg,
            venture: credits(s.vc_pool),
            firm_cash: credits(s.firm_cash),
            runway: s.median_runway as f64,
            wait: s.max_wait as f64,
            traits: world.mean_traits().map(|t| t as f64),
            generation: world.pop.lineage.iter().map(|l| l.generation as f64 + 1.0).sum::<f64>() / world.pop.len().max(1) as f64,
            guests: s.desk_guests as f64,
        });
    }

    fn series(&self, f: impl Fn(&Sample) -> f64) -> PlotPoints<'static> {
        self.samples.iter().map(|s| [s.year, f(s)]).collect()
    }

    pub fn show(&self, ui: &mut egui::Ui) {
        let height = 128.0;
        // A new city starts with room to grow into, not a dot in the middle of nowhere.
        let first = self.samples.front().map_or(0.0, |s| s.year);
        let chart = |ui: &mut egui::Ui, title: &str, (bottom, top): (f64, f64), keys: &[(&str, egui::Color32)], add: &mut dyn FnMut(&mut egui_plot::PlotUi<'_>)| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(title).strong());
            if keys.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
                    for (name, color) in keys {
                        super::map::key(ui, egui::vec2(14.0, 12.0), 10.0, name, |p, r| {
                            p.line_segment([r.left_center(), r.right_center()], egui::Stroke::new(3.0, *color));
                        });
                    }
                });
            }
            Plot::new(title)
                .height(height)
                .allow_drag(false)
                .allow_zoom(false)
                .allow_scroll(false)
                .allow_boxed_zoom(false)
                .allow_double_click_reset(false)
                .include_y(bottom)
                .include_y(top)
                .include_x(first)
                .include_x(first + 2.0)
                .show_grid([false, true])
                .y_axis_min_width(34.0)
                .x_axis_formatter(|mark, _| if mark.value.fract().abs() < 1e-6 { format!("{:.0}", mark.value) } else { String::new() })
                .y_axis_formatter(|mark, _| theme::compact(mark.value))
                .label_formatter(|hover| {
                    Some(match hover {
                        HoverPosition::NearDataPoint { plot_name, position, .. } => {
                            format!("{plot_name}\n{}\n{}", when(position.x), theme::thousands(position.y))
                        }
                        HoverPosition::Elsewhere { position } => when(position.x),
                    })
                })
                .show(ui, |plot_ui| {
                    for &(from, to) in &self.recessions {
                        plot_ui.span(Span::new("", from..=to.max(from + 0.02)).fill(theme::RECESSION_BAND).border_width(0.0));
                    }
                    add(plot_ui)
                });
        };

        let sector_keys: Vec<(&str, egui::Color32)> = (0..NUM_SECTORS).map(|k| (Sector::from_idx(k).name(), theme::SECTOR_COLORS[k])).collect();
        chart(ui, "Your money", (0.0, 1.05e6), &[("Net worth", theme::SERIES_A), ("Loan", theme::SERIES_B), ("Property value", theme::SERIES_C)], &mut |p| {
            p.line(Line::new("Property value", self.series(|s| s.property)).color(theme::SERIES_C).width(2.0));
            p.line(Line::new("Loan", self.series(|s| s.loan)).color(theme::SERIES_B).width(2.0));
            p.line(Line::new("Net worth", self.series(|s| s.net_worth)).color(theme::SERIES_A).width(2.0));
        });
        chart(ui, "Demand by trade (% of normal; recessions shaded)", (0.0, 1.0), &sector_keys, &mut |p| {
            for k in 0..NUM_SECTORS {
                p.line(Line::new(Sector::from_idx(k).name(), self.series(|s| s.demand[k])).color(theme::SECTOR_COLORS[k]).width(2.0));
            }
        });
        chart(ui, "Businesses by trade", (0.0, 1.0), &sector_keys, &mut |p| {
            for k in 0..NUM_SECTORS {
                p.line(Line::new(Sector::from_idx(k).name(), self.series(|s| s.firms[k])).color(theme::SECTOR_COLORS[k]).width(2.0));
            }
        });
        let start = self.samples.front().map_or([1.0; NUM_TRAITS], |s| s.traits);
        let trait_keys: Vec<(&str, egui::Color32)> = (0..NUM_TRAITS).map(|k| (TRAIT_NAMES[k].0, theme::SECTOR_COLORS[k])).collect();
        chart(ui, "How businesses are evolving (average trait, % of the first day)", (90.0, 110.0), &trait_keys, &mut |p| {
            for k in 0..NUM_TRAITS {
                p.line(Line::new(TRAIT_NAMES[k].0, self.series(|s| 100.0 * s.traits[k] / start[k].max(1e-6))).color(theme::SECTOR_COLORS[k]).width(2.0));
            }
        });
        chart(ui, "Average generation", (0.0, 2.0), &[], &mut |p| {
            p.line(Line::new("Generation", self.series(|s| s.generation)).color(theme::SERIES_A).width(2.0));
        });
        if self.samples.iter().any(|s| s.guests > 0.0) {
            chart(ui, "Guests in your workspaces per day", (0.0, 5.0), &[], &mut |p| {
                p.line(Line::new("Guests", self.series(|s| s.guests)).color(theme::SERIES_A).width(2.0));
            });
        }
        chart(ui, "Employees", (0.0, 1.0), &[], &mut |p| {
            p.line(Line::new("Employees", self.series(|s| s.employees)).color(theme::SERIES_A).width(2.0));
        });
        chart(ui, "Occupancy of built suites (%)", (0.0, 100.0), &[], &mut |p| {
            p.line(Line::new("Occupancy", self.series(|s| s.occupancy)).color(theme::SERIES_A).width(2.0));
        });
        chart(ui, "Mean rent per occupied suite per day", (0.0, 1.0), &[], &mut |p| {
            p.line(Line::new("Rent", self.series(|s| s.rent)).color(theme::SERIES_A).width(2.0));
        });
        chart(ui, "Businesses founded and failed per month", (0.0, 1.0), &[("Founded", theme::SERIES_A), ("Failed", theme::SERIES_B)], &mut |p| {
            p.line(Line::new("Founded", self.series(|s| s.founded)).color(theme::SERIES_A).width(2.0));
            p.line(Line::new("Failed", self.series(|s| s.failed)).color(theme::SERIES_B).width(2.0));
        });
        chart(ui, "Median savings (days of fixed costs)", (0.0, 1.0), &[], &mut |p| {
            p.line(Line::new("Savings", self.series(|s| s.runway)).color(theme::SERIES_A).width(2.0));
        });
        chart(ui, "Longest elevator wait (minutes)", (0.0, 1.0), &[], &mut |p| {
            p.line(Line::new("Wait", self.series(|s| s.wait)).color(theme::SERIES_A).width(2.0));
        });
        chart(ui, "Capital (credits)", (0.0, 1.0), &[("Venture pool", theme::SERIES_A), ("Cash held by businesses", theme::SERIES_B)], &mut |p| {
            p.line(Line::new("Venture pool", self.series(|s| s.venture)).color(theme::SERIES_A).width(2.0));
            p.line(Line::new("Cash held by businesses", self.series(|s| s.firm_cash)).color(theme::SERIES_B).width(2.0));
        });
    }
}

/// "Mar 2004" from a decimal year.
fn when(year: f64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = ((year - year.floor()) * 12.0) as usize;
    format!("{} {:.0}", MONTHS[month.min(11)], year.floor())
}
