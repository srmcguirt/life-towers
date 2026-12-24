//! The player's holding company and the projects it owns.
//!
//! Each project is a company of its own, with its own land, loan and investors, so a bank that
//! takes one cannot reach the others. What they share is the player: one bank account, one
//! calendar, one national economy and one tax return.
//!
//! As among the office towers ([`crate::career`]), the money is where the player is: in the books
//! of the project on screen. Every other project borrows the account for its day's business.

use super::plan::Site;
use super::venture::{Account, INFLATION, Stage, Venture};
use super::village::Village;
use crate::rng::philox2;
use crate::world::Money;

/// Something happened in a project the player is not looking at.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// The project's number.
    pub from: u32,
    pub text: String,
}

pub struct Holding {
    seed: u64,
    /// What the player began with.
    start: Money,
    /// Every project but the one on screen.
    away: Vec<Village>,
}

impl Holding {
    /// Begin with one project.
    pub fn begin(site: &'static Site, seed: u64) -> (Holding, Village) {
        let first = Village::new(site, seed);
        (Holding { seed, start: first.venture.balance(Account::Holding), away: Vec::new() }, first)
    }

    /// All projects in the order they began. `here` is the one on screen.
    pub fn projects<'a>(&'a self, here: &'a Village) -> Vec<&'a Village> {
        let mut all: Vec<&Village> = self.away.iter().chain([here]).collect();
        all.sort_by_key(|v| v.number);
        all
    }

    /// Plots the player has no project on, at today's prices.
    pub fn offers(&self, here: &Village) -> Vec<Site> {
        let level = (1.0 + INFLATION).powf(here.world.tick as f64 / 365.0);
        let taken = self.projects(here);
        Site::all().into_iter().filter(|s| taken.iter().all(|v| v.venture.site.id != s.id)).map(|s| s.at_prices(level)).collect()
    }

    /// Start a project on one of the plots on offer, and put it on screen.
    pub fn start(&mut self, here: &mut Village, site: Site) {
        debug_assert!(self.projects(here).iter().all(|v| v.venture.site.id != site.id), "one project to a plot");
        let number = self.away.len() as u32 + 1;
        // Its luck is its own; the economy is everybody's. A project's settings last as long as the game.
        let luck = philox2(self.seed, number as u64, 0, 0x601d).0 & 0x7fff_ffff;
        let venture = Venture::founded(Box::leak(Box::new(site)), luck, here.world.tick as u32, 0);
        let new = Village::among(number, venture, self.seed);
        debug_assert_eq!(new.world.tick, here.world.tick);
        self.away.push(new);
        self.go(here, number);
    }

    /// Put another project on screen. The bank account comes along.
    pub fn go(&mut self, here: &mut Village, number: u32) {
        let Some(next) = self.away.iter_mut().find(|v| v.number == number) else { return };
        lend(here, next);
        std::mem::swap(here, next);
    }

    /// One day passes everywhere. Bills are paid in the order the projects began, whichever is on
    /// screen. Returns what the player should hear about the others.
    pub fn step(&mut self, here: &mut Village) -> Vec<Word> {
        self.one_tax_return(here);
        let mut words = Vec::new();
        for number in 0..=self.away.len() as u32 {
            if here.number == number {
                here.step();
                continue;
            }
            let v = self.away.iter_mut().find(|v| v.number == number).expect("projects are numbered without gaps");
            let (stage, asked, wanted) = (v.venture.stage, v.venture.asks(), applicants(v));
            lend(here, v);
            v.step();
            lend(v, here);
            let moved = v.venture.stage != stage && matches!(v.venture.stage, Stage::Open | Stage::Lost);
            if (moved || !asked && v.venture.asks())
                && let Some((_, text)) = v.venture.news.last()
            {
                words.push(Word { from: number, text: format!("{}: {text}", v.venture.site.name) });
            } else if applicants(v) > wanted {
                words.push(Word { from: number, text: format!("{}: somebody wants a shop.", v.venture.site.name) });
            }
        }
        words
    }

    /// Losses in one project lower the tax on what the others earned in the same year.
    fn one_tax_return(&mut self, here: &mut Village) {
        if self.away.is_empty() || !here.venture.year_ends() {
            return;
        }
        let mut all: Vec<&mut Village> = self.away.iter_mut().chain([here]).collect();
        all.sort_by_key(|v| v.number);
        let mut loss: f64 = all.iter().map(|v| (-v.venture.taxable).max(0.0)).sum();
        let mut used = 0.0;
        for v in all.iter_mut().filter(|v| v.venture.taxable > 0.0) {
            let off = v.venture.taxable.min(loss);
            v.venture.taxable -= off;
            loss -= off;
            used += off;
        }
        for v in all.iter_mut().filter(|v| v.venture.taxable < 0.0) {
            let off = used.min(-v.venture.taxable);
            v.venture.taxable += off;
            used -= off;
        }
    }

    /// How much of the player's cash the projects that are not on screen may still ask for.
    pub fn claims(&self) -> Money {
        self.away.iter().map(|v| v.venture.claim()).sum()
    }

    /// Money is only ever moved, inside a project or between them, so this is always zero.
    pub fn imbalance(&self, here: &Village) -> Money {
        let all = self.projects(here);
        let wired: Money = all.iter().map(|v| v.venture.balance(Account::Outside)).sum();
        all.iter().map(|v| v.venture.imbalance().abs()).sum::<Money>() + (self.start + wired).abs()
    }
}

/// Businesses waiting for the player's answer. A letting agent answers for them.
fn applicants(v: &Village) -> usize {
    if v.world.letting_agent { 0 } else { v.world.applicants.len() }
}

/// Hand over the holding company's bank account.
fn lend(from: &mut Village, to: &mut Village) {
    let cash = from.venture.balance(Account::Holding);
    from.venture.wire(-cash);
    to.venture.wire(cash);
}
