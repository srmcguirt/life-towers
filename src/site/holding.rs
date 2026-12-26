//! The player's holding company and the projects it owns.
//!
//! Each project is a company of its own, with its own land, loan and investors, so a bank that
//! takes one cannot reach the others. What they share is the player: one bank account, one
//! calendar, one national economy and one tax return.
//!
//! Projects in the same place also share the city around them ([`crate::city`]), so one can fill the
//! roads of another, or bring it customers. Cities know nothing of each other.
//!
//! Buildings that the player puts up for others ([`super::jobs`]) are no projects of their own, but
//! they use the same bank account, calendar, cities and tax return.
//!
//! As among the office towers ([`crate::career`]), the money is where the player is: in the books
//! of the project on screen. Every other project borrows the account for its day's business.

use serde::{Deserialize, Serialize};

use super::jobs::Jobs;
use super::lots::No;
use super::partners::{NEUTRAL, PARTNERS};
use super::plan::Site;
use super::venture::{Account, INFLATION, Refusal, Stage, Venture};
use super::village::Village;
use crate::city::{self, City, CityData, Lot};
use crate::rng::philox2;
use crate::world::Money;

/// Something happened in a project the player is not looking at, or on a job for somebody else.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// The project's number. Jobs have none.
    pub from: Option<u32>,
    pub text: String,
}

#[derive(Serialize, Deserialize)]
pub struct Holding {
    seed: u64,
    /// What the player began with.
    start: Money,
    /// Every project but the one on screen.
    pub(super) away: Vec<Village>,
    /// Every city the player has built in or looked at, by the name of its file.
    #[serde(deserialize_with = "super::saved::cities")]
    pub(super) cities: Vec<(String, City)>,
    /// Buildings for other companies.
    #[serde(default)]
    pub jobs: Jobs,
}

impl Holding {
    /// Begin with one project.
    pub fn begin(site: &'static Site, seed: u64) -> (Holding, Village) {
        let mut h = Holding { seed, start: 0, away: Vec::new(), cities: Vec::new(), jobs: Jobs::default() };
        h.found(&site.city, Vec::new(), std::iter::empty());
        let first = Village::new(0, Venture::new(site, seed), h.settle(site), seed);
        h.start = first.venture.balance(Account::Holding);
        (h, first)
    }

    /// The luck of the whole game.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Put a project on the map of its city.
    fn settle(&mut self, site: &Site) -> usize {
        let city = self.city_mut(&site.city);
        let at = site.lot.as_ref().map_or_else(|| city.data.local(site.at), |l| l.at);
        city.place(at)
    }

    /// Open a city that the game knows, if it is not open yet, with the empty lots it had when
    /// the game began. It has lived through every month since, so it makes no difference when the
    /// player first looks at it.
    pub fn open(&mut self, here: &Village, name: &str, lots: impl FnOnce() -> Vec<Lot>) {
        if self.city_named(name).is_none() {
            let (w, month) = (&here.world, city::DAYS as u64);
            self.found(name, lots(), (1..=w.tick / month).map(|m| w.history.cycle(&w.cfg.macro_cycle, m * month).mood as f64));
        }
    }

    /// Put a city in the game that has lived through months in which the national economy was in
    /// these moods.
    fn found(&mut self, name: &str, lots: Vec<Lot>, moods: impl Iterator<Item = f64>) {
        let mut city = City::new(CityData::named(name).expect("a city that the game knows"), self.seed);
        city.lots = lots;
        moods.for_each(|mood| city.step(mood));
        self.cities.push((name.to_owned(), city));
    }

    /// A city that is open.
    pub fn city_named(&self, name: &str) -> Option<&City> {
        self.cities.iter().find(|c| c.0 == name).map(|c| &c.1)
    }

    /// The names of all cities that are open.
    pub fn open_cities(&self) -> impl Iterator<Item = &str> {
        self.cities.iter().map(|c| c.0.as_str())
    }

    /// The city that a project is in.
    pub fn city(&self, of: &Village) -> &City {
        self.city_named(&of.venture.site.city).expect("every project is in a city")
    }

    pub(super) fn city_mut(&mut self, name: &str) -> &mut City {
        &mut self.cities.iter_mut().find(|c| c.0 == name).expect("every project is in a city").1
    }

    /// Say which lots of a project's city are empty. Such a list may not come with the game.
    pub fn list_lots(&mut self, of: &Village, lots: Vec<Lot>) {
        self.city_mut(&of.venture.site.city).lots = lots;
    }

    /// The same for any city that is open. Where the player has no project and no job, it is as if the list had been there from
    /// the start.
    pub fn found_lots(&mut self, here: &Village, name: &str, lots: Vec<Lot>) {
        if self.projects(here).iter().any(|v| v.venture.site.city == name) || self.jobs.all.iter().any(|j| j.offer.city == name) {
            self.city_mut(name).lots = lots;
        } else {
            self.cities.retain(|c| c.0 != name);
            self.open(here, name, || lots);
        }
    }

    /// What could be built on an empty lot in the city of the project on screen, at today's prices.
    pub fn on_lot(&self, here: &Village, lot: &Lot) -> Result<Site, No> {
        self.on_lot_in(&here.venture.site.city, here, lot)
    }

    /// The same in any city that is open.
    pub fn on_lot_in(&self, name: &str, here: &Village, lot: &Lot) -> Result<Site, No> {
        Ok(Site::on_lot(name, self.city_named(name).ok_or(No::Prices)?, lot)?.at_prices(Holding::level(here)))
    }

    /// How much dearer everything is than when the game began.
    pub(super) fn level(here: &Village) -> f64 {
        (1.0 + INFLATION).powf(here.world.tick as f64 / 365.0)
    }

    /// All projects in the order they began. `here` is the one on screen.
    pub fn projects<'a>(&'a self, here: &'a Village) -> Vec<&'a Village> {
        let mut all: Vec<&Village> = self.away.iter().chain([here]).collect();
        all.sort_by_key(|v| v.number);
        all
    }

    /// Plots the player has no project on, at today's prices.
    pub fn offers(&self, here: &Village) -> Vec<Site> {
        let level = Holding::level(here);
        let taken = self.projects(here);
        Site::all().into_iter().filter(|s| taken.iter().all(|v| v.venture.site.id != s.id)).map(|s| s.at_prices(level)).collect()
    }

    /// Start a project on one of the plots on offer or on an empty lot, and put it on screen. The
    /// player has to have their part of the money.
    pub fn start(&mut self, here: &mut Village, site: Site) -> Result<(), Refusal> {
        self.can_start(here, &site)?;
        debug_assert!(self.projects(here).iter().all(|v| v.venture.site.id != site.id), "one project to a plot");
        let number = self.away.len() as u32 + 1;
        // Its luck is its own; the economy is everybody's. A project's settings last as long as the game.
        let luck = philox2(self.seed, number as u64, 0, 0x601d).0 & 0x7fff_ffff;
        let mut venture = Venture::founded(Box::leak(Box::new(site)), luck, here.world.tick as u32, 0);
        // Partners in the same city know the player already.
        if let Some(v) = self.projects(here).into_iter().find(|v| v.venture.site.city == venture.site.city) {
            venture.partners.trust = v.venture.partners.trust;
        }
        // No other builder can have it from now on.
        if let Some(lot) = &venture.site.lot {
            let mine = self.city_mut(&venture.site.city).claim(&lot.id);
            debug_assert!(mine, "an empty lot");
        }
        let spot = self.settle(venture.site);
        let new = Village::new(number, venture, spot, self.seed);
        debug_assert_eq!(new.world.tick, here.world.tick);
        self.away.push(new);
        self.investors_look(here);
        self.go(here, number);
        Ok(())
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
        let year_ends = here.venture.year_ends();
        self.one_tax_return(here);
        self.investors_look(here);
        self.share_time(here);
        let mut words = Vec::new();
        for number in 0..=self.away.len() as u32 {
            if here.number == number {
                here.step();
                continue;
            }
            let v = self.away.iter_mut().find(|v| v.number == number).expect("projects are numbered without gaps");
            let (stage, asked, wanted) = (v.venture.stage, v.venture.asks(), v.waiting());
            lend(here, v);
            v.step();
            lend(v, here);
            let moved = v.venture.stage != stage && matches!(v.venture.stage, Stage::Open | Stage::Lost);
            if (moved || !asked && v.venture.asks())
                && let Some((_, text)) = v.venture.news.last()
            {
                words.push(Word { from: Some(number), text: format!("{}: {text}", v.venture.site.name) });
            } else if v.waiting() > wanted {
                words.push(Word { from: Some(number), text: format!("{}: somebody wants a shop.", v.venture.site.name) });
            }
        }
        words.extend(self.jobs_day(here, year_ends));
        self.word_gets_around(here);
        if here.world.tick % city::DAYS as u64 == 0 {
            self.month(here);
        }
        words
    }

    /// A month passes in every city, once for all the projects there.
    fn month(&mut self, here: &mut Village) {
        let mood = here.world.cycle.mood as f64;
        for (name, city) in &mut self.cities {
            let mut all: Vec<&mut Village> = self.away.iter_mut().chain([&mut *here]).filter(|v| v.venture.site.city == *name).collect();
            all.iter().for_each(|v| city.update(v.spot, v.project()));
            city.step(mood);
            all.iter_mut().for_each(|v| v.hear(city));
        }
    }

    /// What partners think of the player after today is the same all over a city.
    fn word_gets_around(&mut self, here: &mut Village) {
        // Old disappointments fade a little every month.
        let month = here.world.tick % city::DAYS as u64 == 0;
        for (name, _) in &self.cities {
            let mut all: Vec<&mut Village> = self.away.iter_mut().chain([&mut *here]).filter(|v| v.venture.site.city == *name).collect();
            let news: [f64; PARTNERS] = std::array::from_fn(|k| all.iter().map(|v| v.venture.partners.news[k]).sum());
            for v in &mut all {
                let recover = if month { v.venture.site.partners.recover } else { 0.0 };
                let c = &mut v.venture.partners;
                for k in 0..PARTNERS {
                    c.trust[k] = (c.trust[k] + news[k]).clamp(0.0, 100.0);
                    c.trust[k] += (NEUTRAL - c.trust[k]).clamp(0.0, recover);
                }
                c.news = [0.0; PARTNERS];
            }
        }
    }

    /// Losses in one project lower the tax on what the others earned in the same year.
    fn one_tax_return(&mut self, here: &mut Village) {
        if self.away.is_empty() && self.jobs.all.is_empty() || !here.venture.year_ends() {
            return;
        }
        let mut all: Vec<&mut Village> = self.away.iter_mut().chain([here]).collect();
        all.sort_by_key(|v| v.number);
        let mut all: Vec<&mut f64> = all.into_iter().map(|v| &mut v.venture.taxable).chain([self.jobs.taxable()]).collect();
        let mut loss: f64 = all.iter().map(|t| (-**t).max(0.0)).sum();
        let mut used = 0.0;
        for t in all.iter_mut().filter(|t| ***t > 0.0) {
            let off = t.min(loss);
            **t -= off;
            loss -= off;
            used += off;
        }
        for t in all.iter_mut().filter(|t| ***t < 0.0) {
            let off = used.min(-**t);
            **t += off;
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
        all.iter().map(|v| v.venture.imbalance().abs()).sum::<Money>() + self.jobs.imbalance().abs() + (self.start + wired + self.jobs.wired()).abs()
    }
}

/// Hand over the holding company's bank account.
fn lend(from: &mut Village, to: &mut Village) {
    let cash = from.venture.balance(Account::Holding);
    from.venture.wire(-cash);
    to.venture.wire(cash);
}
