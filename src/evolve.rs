//! Businesses as organisms: how they learn from their neighbours, and what stress does.
//!
//! Every business carries six traits. It starts with its parent's, slightly altered. After
//! that it can change them, by a rule in the spirit of Conway's Life: once a month it looks
//! at the businesses around it, and what it does next depends on them and on its own state.
//!
//! * If a neighbour looks more successful, it may copy one trait, part of the way and not
//!   perfectly. All it can see is success, not the reason for it. A neighbour who is only
//!   lucky, or well placed, passes on bad habits as readily as good ones.
//! * Every change is on trial. If the business is worse off three months later, it goes
//!   back to its old ways.
//! * If it is in trouble and nobody nearby is doing better, it tries something at random.
//! * The more stress it is under, the likelier it is to change at all.
//!
//! Changing costs money. A business that waits until it is nearly broke cannot afford to.
//!
//! Few traits are good everywhere. Lean firms are cheap to run and break harder; skilled staff
//! pay off only with enough customers; bold firms win booms and lose slumps. Nothing in the
//! code scores a trait. Businesses that carry the wrong ones for their time and place go
//! under, and the ones left are copied.

use serde::{Deserialize, Serialize};

use crate::rng::{self, Stream};
use crate::world::{Health, Money, TowerWorld, Traits, cents, credits};

pub const NUM_TRAITS: usize = 6;

/// `(name, what a high value is called, what a low value is called)`, in `Traits::to_array` order.
pub const TRAIT_NAMES: [(&str, &str, &str); NUM_TRAITS] = [
    ("Thrift", "Thrifty", "Spends its profits"),
    ("Leanness", "Lean", "Plenty of slack"),
    ("Skill", "Skilled, costly staff", "Cheap, basic staff"),
    ("Rent appetite", "Pays up for space", "Careful about rent"),
    ("Boldness", "Bold", "Cautious"),
    ("Openness", "Quick to learn", "Set in its ways"),
];

/// Lowest and highest value of each trait.
pub const TRAIT_RANGE: [(f32, f32); NUM_TRAITS] = [(0.05, 1.0), (0.7, 1.4), (0.7, 1.4), (0.1, 0.9), (0.4, 2.5), (0.05, 1.0)];

/// The last thing a business changed about itself.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lesson {
    pub day: u64,
    /// Index into [`TRAIT_NAMES`].
    pub what: u8,
    /// The neighbour it copied, or `None` if it was experimenting.
    pub from: Option<u64>,
    pub raised: bool,
}

/// Where a business comes from and what it has picked up since.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lineage {
    /// The business whose ways its founder brought along.
    pub parent: Option<u64>,
    /// First ancestor of the line.
    pub family: u64,
    pub generation: u32,
    pub lessons: u32,
    /// Changes it thought better of.
    pub undone: u32,
    pub last: Option<Lesson>,
    /// A change still being tried out: the old value, and how it was doing before.
    pub trial: Option<(f32, f32)>,
}

impl TowerWorld {
    /// How well a business is doing, as seen from next door: profit per credit of fixed
    /// costs, and whether it looks as if it could ride out a bad spell.
    pub fn apparent_success(&self, i: usize) -> f32 {
        let profit = self.pop.profit_avg[i] / credits(self.pop.burn[i]).max(1.0) as f32;
        profit.clamp(-1.0, 1.0) + self.cfg.evolution.respect_for_savings * (self.pop.runway_days(i) / 60.0).clamp(0.0, 1.5)
    }

    /// The most successful-looking established business within reach of `i`: two floors up
    /// or down, four bays to either side.
    fn role_model(&self, i: usize) -> Option<usize> {
        let (t, f, x) = self.coords(self.pop.suite_idx[i] as usize);
        let mut best: Option<(f32, u64, usize)> = None;
        for ff in f.saturating_sub(2)..=(f + 2).min(self.floors - 1) {
            for xx in x.saturating_sub(4)..=(x + 4).min(self.suites_per_floor - 1) {
                let v = self.idx(t, ff, xx);
                let Some(j) = self.business_at(v).filter(|&j| j != i && self.pop.days_open[j] >= 180) else {
                    continue;
                };
                let seen = (self.apparent_success(j), self.pop.uid[j], j);
                if best.is_none_or(|b| seen.0 > b.0 || (seen.0 == b.0 && seen.1 < b.1)) {
                    best = Some(seen);
                }
            }
        }
        best.map(|b| b.2)
    }

    /// Everybody looks round at the same moment, then everybody changes at once, so the
    /// order they are visited in does not matter. Returns `(copied, experiments)`.
    pub(crate) fn learning_day(&mut self) -> (u32, u32) {
        let e = self.cfg.evolution.clone();
        if e.learning <= 0.0 {
            return (0, 0);
        }
        let mut changes: Vec<(usize, Lesson, f32, Money)> = Vec::new();
        let mut verdicts: Vec<(usize, bool)> = Vec::new();
        for i in 0..self.pop.len() {
            // Once a month, on the day after rent day.
            if !self.pop.is_trading(i) || self.pop.lease_days[i] % self.cfg.firm.rent_every != 0 {
                continue;
            }
            // Did the last change help?
            if let (Some((_, before)), Some(last)) = (self.pop.lineage[i].trial, self.pop.lineage[i].last) {
                if self.tick >= last.day + e.trial_days as u64 {
                    verdicts.push((i, self.apparent_success(i) >= before - 0.02));
                }
                continue;
            }
            let v = self.pop.suite_idx[i] as usize;
            let stress = match self.health(i) {
                Health::Sound => e.curiosity,
                Health::Slipping => 0.7,
                Health::Struggling | Health::Failing => 1.0,
            };
            let draw = |k: u64| (rng::philox2(self.seed, self.tick, self.suite_key[v], Stream::Learn as u64 + 16 * k).0 >> 40) as f32 / (1u64 << 24) as f32;
            if draw(0) >= e.learning * stress * 2.0 * self.pop.openness[i] {
                continue;
            }
            let cost = (self.pop.burn[i] as f64 * e.cost_days as f64).round() as Money;
            if self.pop.cash_reserve[i] - self.pop.rent_due[i] - self.pop.payroll_due[i] < cost {
                continue; // too late: there is nothing left to change with
            }
            let mine = self.pop.traits(i).to_array();
            let what = ((draw(1) * NUM_TRAITS as f32) as usize).min(NUM_TRAITS - 1);
            let slip = (e.copy_error as f64 * rng::gauss(self.seed, self.tick, self.suite_key[v], Stream::Learn as u64 + 160)) as f32;
            let model = self.role_model(i).filter(|&j| self.apparent_success(j) > self.apparent_success(i) + 0.05);
            let (value, from) = match model {
                Some(j) => {
                    let theirs = self.pop.traits(j).to_array()[what];
                    ((mine[what] + e.copy_share * (theirs - mine[what])) * slip.exp(), Some(self.pop.uid[j]))
                }
                None if stress >= 1.0 => (mine[what] * (4.0 * slip).exp(), None),
                None => continue,
            };
            let value = value.clamp(TRAIT_RANGE[what].0, TRAIT_RANGE[what].1);
            changes.push((i, Lesson { day: self.tick, what: what as u8, from, raised: value > mine[what] }, value, cost));
        }
        let (mut copied, mut tried) = (0, 0);
        for (i, lesson, value, cost) in changes {
            let before = self.apparent_success(i);
            let mut traits = self.pop.traits(i).to_array();
            let old = traits[lesson.what as usize];
            traits[lesson.what as usize] = value;
            self.pop.set_traits(i, Traits::from_array(traits));
            self.pop.cash_reserve[i] -= cost;
            self.ledger.external_out += cost;
            let line = &mut self.pop.lineage[i];
            line.lessons += 1;
            line.last = Some(lesson);
            line.trial = Some((old, before));
            *(if lesson.from.is_some() { &mut copied } else { &mut tried }) += 1;
        }
        for (i, keep) in verdicts {
            let line = &mut self.pop.lineage[i];
            let (Some((old, _)), Some(last)) = (line.trial.take(), line.last) else { continue };
            if !keep {
                line.undone += 1;
                let mut traits = self.pop.traits(i).to_array();
                traits[last.what as usize] = old;
                self.pop.set_traits(i, Traits::from_array(traits));
            }
        }
        (copied, tried)
    }

    /// Average traits of the businesses alive today.
    pub fn mean_traits(&self) -> [f32; NUM_TRAITS] {
        let mut sum = [0.0f64; NUM_TRAITS];
        for i in 0..self.pop.len() {
            for (s, t) in sum.iter_mut().zip(self.pop.traits(i).to_array()) {
                *s += t as f64;
            }
        }
        sum.map(|s| (s / self.pop.len().max(1) as f64) as f32)
    }
}

/// The traits that set a business apart, strongest first, in words.
pub fn describe(traits: &Traits) -> Vec<&'static str> {
    let base = Traits::BASELINE.to_array();
    let mut out: Vec<(f32, &str)> = traits
        .to_array()
        .into_iter()
        .enumerate()
        .filter_map(|(k, t)| {
            // How far from ordinary, as a share of the way to the end of the range.
            let (lo, hi) = TRAIT_RANGE[k];
            let off = if t > base[k] { (t - base[k]) / (hi - base[k]) } else { (t - base[k]) / (base[k] - lo) };
            (off.abs() > 0.25).then_some((off.abs(), if off > 0.0 { TRAIT_NAMES[k].1 } else { TRAIT_NAMES[k].2 }))
        })
        .collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|(_, name)| name).collect()
}

/// What a change costs, for display.
pub fn lesson_cost(world: &TowerWorld, i: usize) -> Money {
    cents(credits(world.pop.burn[i]) * world.cfg.evolution.cost_days as f64)
}
