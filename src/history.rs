//! The business cycle, taken from history.
//!
//! `data/us_employment.csv` holds quarterly US employment since 1990 for the whole
//! economy and for the industry closest to each sector. Each series is split into a slow
//! trend and the deviation from it (a Hodrick-Prescott filter on the logarithm). The
//! deviation is the cycle: it says how far above or below normal that industry was in a
//! given quarter, so tech peaks in 2001, finance sags after 2007 and cafes collapse in
//! the spring of 2020, as they did.
//!
//! Employment moves less than sales do, so the deviation is amplified by a sensitivity
//! per sector before it becomes demand. Sensitivities are calibration, not data.
//!
//! ## Remixing
//!
//! Played straight, history holds no surprises, so the city's seed remixes it. The record
//! is cut into its four cycles, each running from normal through boom and bust to normal
//! again. The seed deals them out in a new order and changes how long each lasts, how
//! hard it bites, and which sectors feel it first and worst. The shapes stay real; the
//! timetable does not. `remix` sets how far to go: 0 is history exactly as it happened.

use serde::{Deserialize, Serialize};

use crate::config::{CycleSource, MacroCfg, NS};
use crate::rng::{self, Stream};

const CSV: &str = include_str!("../data/us_employment.csv");
pub const FIRST_YEAR: i32 = 1990;
/// Column of the whole economy; the sectors come before it.
const ALL: usize = NS;

/// Peak and trough months of US recessions, as dated by the National Bureau of Economic Research.
pub const RECESSIONS: [((i32, u32), (i32, u32)); 4] =
    [((1990, 7), (1991, 3)), ((2001, 3), (2001, 11)), ((2007, 12), (2009, 6)), ((2020, 2), (2020, 4))];

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Recession,
    /// Below normal and no longer falling.
    Recovery,
    #[default]
    Normal,
    Boom,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Recession => "Recession",
            Phase::Recovery => "Recovery",
            Phase::Normal => "Normal",
            Phase::Boom => "Boom",
        }
    }
}

/// Where the economy stands on one day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cycle {
    /// Outside demand for each sector relative to normal: 1.0 is normal.
    pub sectors: [f32; NS],
    /// Long-run growth of each sector since the city was founded: 1.0 at the start.
    pub growth: [f32; NS],
    pub economy: f32,
    /// Log deviation of the whole economy from trend, averaged over the past year.
    /// Lenders and property buyers go by this.
    pub mood: f32,
    pub phase: Phase,
    pub sector_phase: [Phase; NS],
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

impl Date {
    /// The date `days` after 1 January of `start_year`, in the ordinary calendar.
    pub fn after(start_year: i32, days: u64) -> Date {
        let z = days_from_civil(start_year, 1, 1) + days as i64 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        Date { year: (yoe + era * 400) as i32 + i32::from(month <= 2), month, day }
    }

    pub fn month_name(&self) -> &'static str {
        MONTHS[self.month as usize - 1]
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {} {}", self.day, self.month_name(), self.year)
    }
}

/// Days from 1970-01-01.
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) as i64 + 2) / 5 + d as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Decimal year of a day in the city's life.
pub fn decimal_year(start_year: i32, tick: u64) -> f64 {
    start_year as f64 + tick as f64 / 365.25
}

/// Quarters at which the economy was back near normal: the seams between cycles.
const SEAMS: [usize; 5] = [0, 28, 59, 98, 140];
/// Quarters of remixed history to deal out before it repeats (a century).
const REMIX_QUARTERS: usize = 400;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct History {
    /// Decimal year of the first entry in `deviation`.
    origin: f64,
    /// Recessions as decimal years, within the first lap of `deviation`.
    recessions: Vec<(f64, f64)>,
    /// Log deviation from trend per quarter: the sectors, then the whole economy.
    deviation: Vec<[f32; NS + 1]>,
    /// Log of the trend, relative to the first quarter.
    trend: Vec<[f32; NS + 1]>,
}

impl History {
    pub fn new(cfg: &MacroCfg, seed: u64) -> Self {
        let rows: Vec<[f64; NS + 1]> = CSV
            .lines()
            .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
            .map(|l| {
                let v: Vec<f64> = l.split(',').skip(1).map(|x| x.parse::<f64>().expect("number in history").ln()).collect();
                std::array::from_fn(|k| v[(k + 1) % (NS + 1)])
            })
            .collect();
        let mut deviation = vec![[0.0; NS + 1]; rows.len()];
        let mut trend = deviation.clone();
        for k in 0..=NS {
            let series: Vec<f64> = rows.iter().map(|r| r[k]).collect();
            let smooth = hp_trend(&series, cfg.trend_smoothing);
            for (i, (&y, &t)) in series.iter().zip(&smooth).enumerate() {
                deviation[i][k] = (y - t) as f32;
                trend[i][k] = (t - smooth[0]) as f32;
            }
        }
        let month = |(y, m): (i32, u32)| y as f64 + (m - 1) as f64 / 12.0;
        let recessions: Vec<(f64, f64)> = RECESSIONS.iter().map(|&(a, b)| (month(a), month(b) + 1.0 / 12.0)).collect();
        let real = History { origin: FIRST_YEAR as f64, recessions, deviation, trend };
        if cfg.remix > 0.0 { real.remixed(cfg, seed) } else { real }
    }

    /// Deal the four real cycles out again in an order, and at a length and strength, that
    /// follow from the seed.
    fn remixed(&self, cfg: &MacroCfg, seed: u64) -> History {
        let r = cfg.remix;
        let origin = cfg.start_year as f64;
        // Independent draws in [-1, 1], one per (cycle dealt, purpose).
        let draw = |deal: usize, purpose: usize| 2.0 * rng::unit(seed, deal as u64, purpose as u64, Stream::History) - 1.0;
        let mut out: Vec<[f32; NS + 1]> = Vec::with_capacity(REMIX_QUARTERS + 64);
        let mut recessions = Vec::new();
        let (mut hand, mut last): (Vec<usize>, usize) = (Vec::new(), usize::MAX);
        let mut deal = 0;
        while out.len() < REMIX_QUARTERS {
            if hand.is_empty() {
                hand = (0..SEAMS.len() - 1).collect();
            }
            // Each cycle comes up once per round, never twice running. Below full strength
            // the seed only sometimes overrules the real order.
            let mut pick = 0;
            if rng::unit(seed, deal as u64, 90, Stream::History) < r {
                pick = (rng::unit(seed, deal as u64, 91, Stream::History) * hand.len() as f32) as usize % hand.len();
            }
            if hand[pick] == last && hand.len() > 1 {
                pick = (pick + 1) % hand.len();
            }
            let which = hand.remove(pick);
            last = which;
            let (from, to) = (SEAMS[which] as f64, SEAMS[which + 1] as f64);
            let stretch = (0.35 * r * draw(deal, 0)).exp() as f64;
            let quarters = ((to - from) * stretch).round().max(8.0) as usize;
            let depth = (0.45 * r * draw(deal, 1)).exp();
            let force: [f32; NS + 1] = std::array::from_fn(|k| if k == ALL { depth } else { depth * (0.3 * r * draw(deal, 10 + k)).exp() });
            let lag: [f64; NS + 1] = std::array::from_fn(|k| if k == ALL { 0.0 } else { (2.0 * r * draw(deal, 20 + k)) as f64 });
            let start = out.len();
            let before = out.last().copied();
            for q in 0..quarters {
                let at = from + q as f64 / stretch;
                out.push(std::array::from_fn(|k| {
                    let x = (at - lag[k]).clamp(0.0, self.deviation.len() as f64 - 1.001);
                    let (i, f) = (x as usize, x.fract() as f32);
                    force[k] * (self.deviation[i][k] + f * (self.deviation[i + 1][k] - self.deviation[i][k]))
                }));
            }
            // Ease each cycle in from where the last one left off.
            if let Some(before) = before {
                let ease = 6.min(quarters);
                let jump: [f32; NS + 1] = std::array::from_fn(|k| before[k] - out[start][k]);
                for q in 0..ease {
                    let left = 1.0 - (q + 1) as f32 / (ease + 1) as f32;
                    for k in 0..=NS {
                        out[start + q][k] += jump[k] * left;
                    }
                }
            }
            for &(a, b) in &self.recessions {
                let q = |year: f64| (year - self.origin) * 4.0;
                if q(a) >= from && q(a) < to {
                    let place = |year: f64| origin + (start as f64 + (q(year) - from) * stretch) / 4.0;
                    recessions.push((place(a), place(b)));
                }
            }
            deal += 1;
        }
        let trend = self.trend.iter().map(|row| std::array::from_fn(|k| row[k] * (1.0 + 0.35 * r * draw(0, 40 + k)))).collect();
        History { origin, recessions, deviation: out, trend }
    }

    pub fn years(&self) -> f64 {
        self.deviation.len() as f64 / 4.0
    }

    /// Log deviations and log trends at a decimal year. Past the end of the data the
    /// cycles start over from the beginning, and the trend stays where it got to.
    fn at(&self, year: f64) -> ([f32; NS + 1], [f32; NS + 1]) {
        let n = self.deviation.len();
        // Figures are averages, so they sit mid-quarter.
        let split = |q: f64| (q.floor() as i64, (q - q.floor()) as f32);
        let (i, frac) = split((year - self.origin) * 4.0 - 0.5);
        let (j, part) = split((year - FIRST_YEAR as f64) * 4.0 - 0.5);
        let mix = |a: [f32; NS + 1], b: [f32; NS + 1], t: f32| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
        let wrap = |i: i64| self.deviation[if i < 0 { 0 } else { i as usize % n }];
        let hold = |j: i64| self.trend[j.clamp(0, self.trend.len() as i64 - 1) as usize];
        (mix(wrap(i), wrap(i + 1), frac), mix(hold(j), hold(j + 1), part))
    }

    /// Demand multiplier of every sector at a decimal year, without long-run growth.
    pub fn sector_multipliers(&self, cfg: &MacroCfg, year: f64) -> [f32; NS] {
        let dev = self.at(year).0;
        std::array::from_fn(|k| amplify(cfg.sensitivity[k] * dev[k]))
    }

    pub fn cycle(&self, cfg: &MacroCfg, tick: u64) -> Cycle {
        if cfg.source == CycleSource::Wave {
            let wave = |t: f32| cfg.amplitude * (std::f32::consts::TAU * t / cfg.period as f32).sin();
            let now = wave((tick % cfg.period as u64) as f32);
            let phase = if now > 0.3 * cfg.amplitude {
                Phase::Boom
            } else if now < -0.3 * cfg.amplitude {
                Phase::Recession
            } else {
                Phase::Normal
            };
            let mood = now / cfg.economy_sensitivity.max(1.0);
            return Cycle { sectors: [1.0 + now; NS], growth: [1.0; NS], economy: 1.0 + now, mood, phase, sector_phase: [phase; NS] };
        }
        let year = decimal_year(cfg.start_year, tick);
        let (dev, trend) = self.at(year);
        let before = self.at(year - 0.5).0;
        let start = self.at(cfg.start_year as f64).1;
        let phase = |k: usize| {
            let calm = 0.012;
            if dev[k] - before[k] < -calm {
                Phase::Recession
            } else if dev[k] < -calm {
                Phase::Recovery
            } else if dev[k] > calm {
                Phase::Boom
            } else {
                Phase::Normal
            }
        };
        let overall = match phase(ALL) {
            _ if self.in_recession(year) => Phase::Recession,
            Phase::Recession => Phase::Recovery, // slipping, but not an official recession
            p => p,
        };
        let mood = (0..4).map(|q| self.at(year - 0.25 * q as f64).0[ALL]).sum::<f32>() / 4.0;
        Cycle {
            sectors: std::array::from_fn(|k| amplify(cfg.sensitivity[k] * dev[k])),
            growth: std::array::from_fn(|k| (cfg.growth * (trend[k] - start[k])).exp()),
            economy: amplify(cfg.economy_sensitivity * dev[ALL]),
            mood,
            phase: overall,
            sector_phase: std::array::from_fn(phase),
        }
    }

    /// Is this year inside a recession? Without a remix these are the official US dates.
    pub fn in_recession(&self, year: f64) -> bool {
        let y = self.origin + (year - self.origin).rem_euclid(self.years());
        self.recessions.iter().any(|&(from, to)| y >= from && y < to)
    }

    /// Recession spans, in decimal years, that overlap `[from, to]`.
    pub fn recessions_between(&self, from: f64, to: f64) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        let mut lap = 0.0;
        while self.origin + lap < to {
            out.extend(self.recessions.iter().map(|&(a, b)| (a + lap, b + lap)).filter(|&(a, b)| b > from && a < to).map(|(a, b)| (a.max(from), b.min(to))));
            lap += self.years();
        }
        out
    }
}

fn amplify(x: f32) -> f32 {
    x.exp().clamp(0.2, 2.5)
}

/// Hodrick-Prescott trend: minimise `sum (y-t)^2 + lambda * sum (second difference of t)^2`.
/// The normal equations are five-banded, so elimination needs no pivoting.
fn hp_trend(y: &[f64], lambda: f64) -> Vec<f64> {
    let n = y.len();
    let mut a = vec![[0.0f64; 5]; n]; // a[i][2 + j - i]
    for (i, row) in a.iter_mut().enumerate() {
        row[2] = 1.0;
        for start in i.saturating_sub(2)..=i.min(n - 3) {
            let c = [1.0, -2.0, 1.0];
            for (j, cj) in c.iter().enumerate() {
                row[2 + start + j - i] += lambda * c[i - start] * cj;
            }
        }
    }
    let mut x = y.to_vec();
    for i in 0..n {
        for r in i + 1..(i + 3).min(n) {
            let m = a[r][2 + i - r] / a[i][2];
            for j in i..(i + 3).min(n) {
                let v = a[i][2 + j - i];
                a[r][2 + j - r] -= m * v;
            }
            x[r] -= m * x[i];
        }
    }
    for i in (0..n).rev() {
        for j in i + 1..(i + 3).min(n) {
            x[i] -= a[i][2 + j - i] * x[j];
        }
        x[i] /= a[i][2];
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimConfig;

    #[test]
    fn calendar_matches_known_dates() {
        assert_eq!(Date::after(1990, 0).to_string(), "1 Jan 1990");
        assert_eq!(Date::after(1990, 365).to_string(), "1 Jan 1991");
        assert_eq!(Date::after(2000, 59).to_string(), "29 Feb 2000");
        assert_eq!(Date::after(1990, 10_957).to_string(), "1 Jan 2020");
    }

    #[test]
    fn trend_of_a_straight_line_is_the_line() {
        let y: Vec<f64> = (0..40).map(|i| 3.0 + 0.5 * i as f64).collect();
        for (a, b) in y.iter().zip(hp_trend(&y, 1600.0)) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    /// The point of using real data: each sector's own crisis has to land where it did.
    #[test]
    fn sectors_boom_and_bust_when_they_really_did() {
        let mut cfg = SimConfig::default().macro_cycle;
        cfg.remix = 0.0;
        let h = History::new(&cfg, 1);
        let at = |year: f64| h.sector_multipliers(&cfg, year);
        let (retail, tech, finance, cafe, _logistics) = (0, 1, 2, 3, 4);
        assert!(at(2001.1)[tech] > 1.15 && at(2003.5)[tech] < 0.95, "dot-com: {} then {}", at(2001.1)[tech], at(2003.5)[tech]);
        assert!(at(2007.0)[finance] > 1.08 && at(2010.5)[finance] < 0.95, "2008: {} then {}", at(2007.0)[finance], at(2010.5)[finance]);
        assert!(at(2007.5)[retail] > at(2009.9)[retail] + 0.1);
        assert!(at(2020.4)[cafe] < 0.5 * at(2019.9)[cafe], "covid: {} then {}", at(2019.9)[cafe], at(2020.4)[cafe]);
        assert!(h.in_recession(2008.5) && !h.in_recession(2005.0));
        assert!(h.in_recession(2008.5 + h.years()), "history repeats after the data ends");
    }

    #[test]
    fn the_seed_deals_a_different_but_repeatable_history() {
        let mut cfg = SimConfig::default().macro_cycle;
        cfg.remix = 1.0;
        let path = |seed: u64| {
            let h = History::new(&cfg, seed);
            (0..160).map(|q| h.sector_multipliers(&cfg, 1990.0 + q as f64 / 4.0)).collect::<Vec<_>>()
        };
        assert_eq!(path(5), path(5));
        assert_ne!(path(5), path(6));
        for seed in 0..40 {
            let h = History::new(&cfg, seed);
            // Every city still lives through real-looking cycles: several recessions, no
            // sudden cliffs where two cycles were joined, and booms as well as busts.
            let slumps = h.recessions_between(1990.0, 2025.0);
            assert!((2..=8).contains(&slumps.len()), "seed {seed}: {} recessions", slumps.len());
            let p = path(seed);
            for k in [0, 1, 2, 4] {
                let step = p.windows(2).map(|w| (w[1][k] - w[0][k]).abs()).fold(0.0, f32::max);
                assert!(step < 0.9, "seed {seed}, sector {k}: a jump of {step} in one quarter");
                assert!(p.iter().any(|m| m[k] > 1.05) && p.iter().any(|m| m[k] < 0.95));
            }
        }
    }
}
