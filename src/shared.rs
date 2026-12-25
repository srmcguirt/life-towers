//! Shared workspaces: desks the player rents out by the day.
//!
//! There is no tenant and no lease. Freelancers decide every morning whether to come in,
//! going by the price, the trip, the state of the place, whether there is coffee nearby
//! and how well known it is. Good days pay better than a lease and bad days still cost a
//! host and a pot of coffee. While they are in, freelancers shop and eat like anyone
//! else, so a busy workspace helps the cafes around it. Now and then a regular outgrows
//! their desk and applies for an office of their own.
//!
//! More people go freelance when businesses are laying staff off, which makes this one of
//! the few trades that holds up in a recession.

use serde::{Deserialize, Serialize};

use crate::config::NS;
use crate::rng::{self, Stream};
use crate::world::{ActionError, Money, Sector, TowerWorld, cents, credits};

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    /// Anchor of the office.
    pub office: u32,
    /// What a desk costs for the day, in credits.
    pub price: f32,
    pub days_open: u32,
    /// People who came in today.
    pub guests: u16,
    /// Takings less running costs: today, and averaged over about a month.
    pub profit: Money,
    pub profit_avg: f32,
}

impl TowerWorld {
    pub fn workspace_at(&self, idx: usize) -> Option<&Workspace> {
        let at = self.anchor_of(idx) as u32;
        self.workspaces.iter().find(|w| w.office == at)
    }

    pub fn desks(&self, idx: usize) -> u16 {
        self.cfg.workspace.desks_per_bay * self.bays_of(idx) as u16
    }

    pub fn is_shared(&self, idx: usize) -> bool {
        self.property.fit[idx] == crate::property::Fit::Shared
    }

    pub fn set_desk_price(&mut self, idx: usize, price: f32) -> Result<(), ActionError> {
        let at = self.anchor_of(idx) as u32;
        let w = self.workspaces.iter_mut().find(|w| w.office == at).ok_or(ActionError::NothingToDo)?;
        w.price = if price.is_finite() { price.clamp(0.5, 50.0) } else { w.price };
        Ok(())
    }

    /// Freelancers around a tower who might take a desk today.
    pub fn freelancers(&self) -> f32 {
        let c = &self.cfg.workspace;
        let tech = self.cycle.growth[Sector::TechStartup.idx()].sqrt();
        c.freelancers * tech * (1.0 + c.recession_boost * (1.0 - self.cycle.economy)).clamp(0.5, 2.0)
    }

    /// How strongly a workspace draws people, in desks.
    fn pull(&self, w: &Workspace) -> f32 {
        let c = &self.cfg.workspace;
        let v = w.office as usize;
        let trip = (-self.minutes_from_street(v) / c.patience_minutes).exp();
        let price = (c.price / w.price).powf(c.price_sensitivity);
        let known = 0.35 + 0.65 * (w.days_open as f32 / c.ramp_days as f32).min(1.0);
        let state = 0.6 + 0.6 * self.property.condition[v];
        let coffee = 0.85 + 0.3 * self.fill[v * NS + Sector::AmenityCafe.idx()];
        self.desks(v) as f32 * trip * price * known * state * coffee
    }

    /// Decide who comes in today. Run before demand is spread, as guests are customers too.
    pub(crate) fn open_workspaces(&mut self) {
        if self.workspaces.is_empty() {
            return;
        }
        let pulls: Vec<f32> = self.workspaces.iter().map(|w| self.pull(w)).collect();
        let mut per_tower = vec![0.0f32; self.num_towers];
        for (w, p) in self.workspaces.iter().zip(&pulls) {
            per_tower[self.coords(w.office as usize).0] += p;
        }
        let around = self.freelancers();
        let elsewhere = self.cfg.workspace.stay_home;
        for k in 0..self.workspaces.len() {
            let v = self.workspaces[k].office as usize;
            if self.property.works[v] > 0 {
                self.workspaces[k].guests = 0;
                continue;
            }
            let t = self.coords(v).0;
            let mood = 1.0 + 0.25 * rng::signed_unit(self.seed, self.tick, self.suite_key[v], Stream::Shared);
            let want = around * pulls[k] / (per_tower[t] + elsewhere) * mood;
            self.workspaces[k].guests = (want.round() as u16).min(self.desks(v));
        }
    }

    /// Guests' own shopping: `(suite * NS + sector, credits wanted)`. People outside the
    /// city's payroll, so their money comes from outside too.
    pub(crate) fn guest_needs(&self) -> Vec<(usize, f32)> {
        let need = &self.cfg.workspace.needs;
        self.workspaces
            .iter()
            .filter(|w| w.guests > 0)
            .flat_map(|w| (0..NS).filter(|&s| need[s] > 0.0).map(move |s| (w.office as usize * NS + s, w.guests as f32 * need[s])))
            .collect()
    }

    /// Close the workspaces' books for the day.
    pub(crate) fn workspace_day(&mut self) -> Money {
        let mut taken = 0;
        for k in 0..self.workspaces.len() {
            let w = self.workspaces[k];
            let v = w.office as usize;
            if self.property.works[v] > 0 {
                continue;
            }
            let takings = cents((w.guests as f32 * w.price) as f64);
            let cost = cents(self.cfg.workspace.running_cost as f64 * self.bays_of(v) as f64);
            self.ledger.external_in += takings;
            self.ledger.player += takings - cost;
            // Half goes on the host's wages, the rest on coffee and broadband.
            self.ledger.households += cost / 2;
            self.ledger.external_out += cost - cost / 2;
            taken += takings;
            let w = &mut self.workspaces[k];
            w.days_open += 1;
            w.profit = takings - cost;
            w.profit_avg += (credits(takings - cost) as f32 - w.profit_avg) / 30.0;
        }
        taken
    }

    /// Does a regular want an office of their own today? Returns the vacant office they like.
    pub(crate) fn graduate(&self) -> Option<usize> {
        let regulars: u32 = self.workspaces.iter().map(|w| w.guests as u32).sum();
        let chance = regulars as f32 * self.cfg.workspace.graduate_rate;
        let (a, b) = rng::philox2(self.seed, self.tick, 0, Stream::Shared as u64 + 16);
        if regulars == 0 || (a >> 40) as f32 / (1u64 << 24) as f32 >= chance {
            return None;
        }
        let mine: Vec<usize> = (0..self.total_suites()).filter(|&v| self.lettable(v) && self.controls(v)).collect();
        (!mine.is_empty()).then(|| mine[(b % mine.len() as u64) as usize])
    }
}
