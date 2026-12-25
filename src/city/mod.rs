//! A whole city around the player's projects: its people, homes, jobs, roads, services, zoning
//! and empty lots, neighborhood by neighborhood.
//!
//! Nothing here knows about any one place. A city is a file in `data/cities/`, made from
//! government counts (in the US by `tools/make_city.py`), and [`City`] is what becomes of it in one game.
//! Cities share no state, so a player with projects in several simply has several.
//!
//! A city moves once a month:
//!
//! 1. **Jobs** follow the country's economy and the city's own growth.
//! 2. **People** move to neighborhoods with empty homes, short queues and good services.
//! 3. **Builders** add homes where zoning leaves room, and take up empty lots.
//! 4. **Roads** fill with the trips that homes, jobs and shops cause.
//! 5. **Services** (schools, clinics, city offices) follow the people, some years behind.
//! 6. **The council** decides once a year where more homes may be built.
//!
//! No money moves here. The businesses in [`crate::tick`] and the project in [`crate::site`] keep
//! their own books, and learn from [`City::custom`] how many customers reach them.

mod data;

pub use data::{CityData, Land, Lot, LotUse, Settings, Zone};

use serde::{Deserialize, Serialize};

use crate::config::NS;
use crate::rng::{self, Stream};

pub const DAYS: u32 = 30;
const YEAR: f64 = 365.0 / DAYS as f64;

/// Something a player has built, as the city sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// Homes with somebody living in them.
    pub households: f64,
    /// Square feet of shops, clinics and offices that are let.
    pub shops: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Placed {
    zone: usize,
    at: [f64; 2],
    now: Project,
    /// Customers per person working in shops here, by trade, when the game began.
    usual: [f64; NS],
}

/// One neighborhood today.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub homes: f64,
    pub households: f64,
    /// Homes that zoning allows.
    pub allowed: f64,
    pub jobs: f64,
    /// People working in schools, health and public offices.
    pub services: f64,
    /// Cars a day on its busiest road.
    pub cars: f64,
    /// Driving time next to an empty road: 1.0 is no queue.
    pub queue: f64,
    /// People per school, clinic and office next to when the game began.
    pub crowding: f64,
}

/// What the city did, for the player to read.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vote {
    pub month: u32,
    pub zone: usize,
    pub yes: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct City {
    #[serde(deserialize_with = "data::frozen")]
    pub data: &'static CityData,
    seed: u64,
    pub month: u32,
    pub places: Vec<Place>,
    pub lots: Vec<Lot>,
    pub votes: Vec<Vote>,
    projects: Vec<Placed>,
    start: Vec<Place>,
    /// Trips around each neighborhood when the game began.
    trips: Vec<f64>,
    /// Households and service jobs around each neighborhood when the game began.
    usual: Vec<[f64; 2]>,
}

/// What each neighborhood shares with those nearby.
fn shared(near: &[Vec<(u32, f64)>], of: impl Fn(usize) -> f64) -> Vec<f64> {
    near.iter().map(|n| n.iter().map(|&(j, w)| w * of(j as usize)).sum::<f64>().max(1e-9)).collect()
}

impl City {
    pub fn new(data: &'static CityData, seed: u64) -> City {
        let set = Settings::usual();
        let places: Vec<Place> = data
            .zones
            .iter()
            .map(|z| Place {
                homes: z.homes,
                households: z.lived_in,
                allowed: z.homes + (z.km2 * set.homes.per_km2).min(z.homes * set.homes.most),
                jobs: z.all_jobs,
                services: z.services,
                cars: z.cars,
                queue: set.queue(z.cars, z.lanes),
                crowding: 1.0,
            })
            .collect();
        let mut city = City { data, seed, month: 0, start: places.clone(), places, lots: Vec::new(), votes: Vec::new(), projects: Vec::new(), trips: Vec::new(), usual: Vec::new() };
        city.trips = city.activity();
        let [homes, services] = [shared(&data.served, |j| data.zones[j].lived_in), shared(&data.served, |j| data.zones[j].services)];
        city.usual = homes.into_iter().zip(services).map(|(h, s)| [h, s]).collect();
        city
    }

    /// Put a player's project on the map, in kilometres from the middle of the city.
    pub fn place(&mut self, at: [f64; 2]) -> usize {
        let zone = self.data.zone_at(at);
        self.projects.push(Placed { zone, at, now: Project::default(), usual: [1.0; NS] });
        let id = self.projects.len() - 1;
        self.projects[id].usual = self.per_worker(zone, at);
        id
    }

    pub fn update(&mut self, project: usize, now: Project) {
        self.projects[project].now = now;
    }

    /// Where a project is, in kilometres from the middle of the city.
    pub fn spot(&self, project: usize) -> [f64; 2] {
        self.projects[project].at
    }

    pub fn zone_of(&self, project: usize) -> usize {
        self.projects[project].zone
    }

    /// The neighborhood a project stands in, today.
    pub fn around(&self, project: usize) -> &Place {
        &self.places[self.projects[project].zone]
    }

    /// Customers for each shop near a project, by trade, next to when the game began. New shops
    /// share the customers there are; new neighbors bring more. The city's overall growth is left
    /// out, because the businesses' own simulation already has it.
    pub fn custom(&self, project: usize) -> [f64; NS] {
        let p = &self.projects[project];
        let (now, growth) = (self.per_worker(p.zone, p.at), self.spending() / self.data.spending);
        // Shops have grown with the city's jobs, and customers with its people.
        let shops = self.places.iter().map(|z| z.jobs).sum::<f64>() / self.start.iter().map(|z| z.jobs).sum::<f64>();
        std::array::from_fn(|s| if p.usual[s] > 0.0 { now[s] / p.usual[s] * shops / growth } else { 1.0 })
    }

    /// What the shops at a place could take today, in no unit in particular: to compare places
    /// of the same city.
    pub fn trade(&self, at: [f64; 2]) -> f64 {
        let each = self.per_worker(self.data.zone_at(at), at);
        let all: f64 = self.data.mix.iter().sum();
        each.iter().zip(&self.data.mix).map(|(a, jobs)| a * jobs / all).sum()
    }

    /// How much the roads and services around a project have suffered from the project itself, in
    /// points of its neighbors' support.
    pub fn nuisance(&self, project: usize) -> f64 {
        let set = Settings::usual();
        let p = &self.projects[project];
        let z = p.zone;
        let here = &self.places[z];
        let without = set.queue((here.cars - set.trips(&p.now)).max(0.0), self.data.zones[z].lanes);
        let people: f64 = self.data.served[z].iter().map(|&(j, w)| w * self.places[j as usize].households).sum();
        let more = p.now.households / (people - p.now.households).max(1.0);
        set.project.queue * (here.queue / without - 1.0) + set.project.crowding * more * here.crowding
    }

    /// Empty lots nobody has built on yet.
    pub fn free_lots(&self) -> impl Iterator<Item = &Lot> {
        self.lots.iter().filter(|l| l.taken.is_none())
    }

    /// Take a lot off the market. False if somebody was quicker.
    pub fn claim(&mut self, id: &str) -> bool {
        let month = self.month;
        match self.lots.iter_mut().find(|l| l.id == id && l.taken.is_none()) {
            Some(l) => {
                l.taken = Some(month);
                true
            }
            None => false,
        }
    }

    /// Totals inside the city limits.
    pub fn total(&self, of: impl Fn(&Place) -> f64) -> f64 {
        self.data.zones.iter().zip(&self.places).filter(|(z, _)| z.inside).map(|(_, p)| of(p)).sum()
    }

    pub fn people(&self) -> f64 {
        self.data.zones.iter().zip(&self.places).filter(|(z, _)| z.inside).map(|(z, p)| z.people_per_home() * p.households).sum()
    }

    /// Jobs in the whole area, next to what its people were used to: below 1.0 people are out of work.
    pub fn work(&self) -> f64 {
        let share = |p: &[Place]| p.iter().map(|z| z.jobs).sum::<f64>() / p.iter().map(|z| z.households).sum::<f64>();
        share(&self.places) / share(&self.start)
    }

    /// A month passes. `mood` is how far the country's employment is above or below its trend.
    pub fn step(&mut self, mood: f64) {
        self.month += 1;
        self.work_and_move(mood);
        self.build(mood);
        self.drive();
        self.serve();
        if self.month % 12 == 0 {
            self.council();
        }
        self.sell_lots(mood);
    }

    fn years(&self) -> f64 {
        self.month as f64 / YEAR
    }

    fn work_and_move(&mut self, mood: f64) {
        let set = Settings::usual();
        let grown = set.grown(self.data.jobs_growth, self.years()).0 * (1.0 + mood);
        for (p, s) in self.places.iter_mut().zip(&self.start) {
            p.jobs = s.jobs * grown;
        }
        // People come as homes are built for them: the area keeps the share of empty homes it had.
        let kept = self.start.iter().map(|z| z.households).sum::<f64>() / self.start.iter().map(|z| z.homes).sum::<f64>();
        let homes: f64 = self.places.iter().map(|z| z.homes).sum();
        let coming = homes * kept - self.places.iter().map(|z| z.households).sum::<f64>();
        if coming > 0.0 {
            let want: Vec<f64> = (0..self.places.len()).map(|i| self.spare(i, set) * self.appeal(i)).collect();
            let all: f64 = want.iter().sum();
            for i in 0..want.len() {
                let spare = self.spare(i, set);
                self.places[i].households += (coming * want[i] / all.max(1e-9)).min(spare);
            }
        }
    }

    fn spare(&self, i: usize, set: &Settings) -> f64 {
        let p = &self.places[i];
        (p.homes * (1.0 - set.homes.needs_room) - p.households).max(0.0)
    }

    /// What movers think of a neighborhood, next to when the game began.
    pub fn appeal(&self, i: usize) -> f64 {
        let set = Settings::usual();
        let (p, s) = (&self.places[i], &self.start[i]);
        (p.queue / s.queue).powf(-set.homes.appeal_queue) * p.crowding.max(0.1).powf(-set.homes.appeal_services)
    }

    fn build(&mut self, mood: f64) {
        let set = Settings::usual();
        let (size, growth) = set.grown(self.data.homes_growth, self.years());
        let rate = growth / YEAR * size * (set.homes.slump * mood).exp();
        // Outside the city limits nobody votes and every neighborhood grows alike.
        for (i, z) in self.data.zones.iter().enumerate().filter(|(_, z)| !z.inside) {
            self.places[i].homes += (self.start[i].homes * rate).max(0.0) * f64::from(z.km2 > 0.0);
        }
        let new = rate.max(0.0) * self.data.zones.iter().zip(&self.start).filter(|(z, _)| z.inside).map(|(_, s)| s.homes).sum::<f64>();
        let want: Vec<f64> = (0..self.places.len())
            .map(|i| if self.data.zones[i].inside { (self.places[i].allowed - self.places[i].homes).max(0.0) * self.appeal(i) } else { 0.0 })
            .collect();
        let room: f64 = want.iter().sum();
        for (p, w) in self.places.iter_mut().zip(&want).filter(|(_, w)| **w > 0.0) {
            p.homes = (p.homes + new * w / room).min(p.allowed);
        }
    }

    /// Trips that use the same roads as each neighborhood's own.
    fn activity(&self) -> Vec<f64> {
        let t = &Settings::usual().travel;
        let own: Vec<f64> = self.places.iter().map(|p| t.household_trips * p.households + t.job_trips * p.jobs).collect();
        shared(&self.data.near, |j| own[j])
    }

    fn drive(&mut self) {
        let set = Settings::usual();
        let now = self.activity();
        for (i, z) in self.data.zones.iter().enumerate() {
            let p = &mut self.places[i];
            p.cars = z.cars * now[i] / self.trips[i].max(1e-9);
        }
        for q in &self.projects {
            self.places[q.zone].cars += set.trips(&q.now);
        }
        for (z, p) in self.data.zones.iter().zip(&mut self.places) {
            p.queue = set.queue(p.cars, z.lanes);
        }
    }

    fn serve(&mut self) {
        let set = Settings::usual();
        let mut living: Vec<f64> = self.places.iter().map(|p| p.households).collect();
        for q in &self.projects {
            living[q.zone] += q.now.households;
        }
        let need: Vec<f64> = shared(&self.data.served, |j| living[j]).iter().zip(&self.usual).map(|(now, then)| now / then[0]).collect();
        for (i, p) in self.places.iter_mut().enumerate() {
            p.services += (self.start[i].services * need[i] - p.services) / (set.services.catch_up * YEAR);
        }
        let has = shared(&self.data.served, |j| self.places[j].services);
        for (i, p) in self.places.iter_mut().enumerate() {
            p.crowding = need[i] / (has[i] / self.usual[i][1]).max(0.01);
        }
    }

    /// Once a year, neighborhoods that are full ask for more homes. Neighbors stuck in traffic
    /// and in full schools talk the council out of it.
    fn council(&mut self) {
        let set = Settings::usual();
        for i in 0..self.places.len() {
            let (p, s) = (self.places[i], self.start[i]);
            if !self.data.zones[i].inside || p.homes < 1.0 || p.allowed - p.homes > set.zoning.tight * p.homes {
                continue;
            }
            let worse = (p.queue / s.queue - 1.0).max(0.0) + (p.crowding - 1.0).max(0.0);
            let yes = (rng::unit(self.seed, self.month as u64, i as u64, Stream::Council) as f64) < set.zoning.usual * (-set.zoning.strain * worse).exp();
            if yes {
                self.places[i].allowed += set.zoning.grant * p.homes;
            }
            self.votes.push(Vote { month: self.month, zone: i, yes });
        }
    }

    fn sell_lots(&mut self, mood: f64) {
        let set = Settings::usual();
        let usual = set.lots.sold / YEAR * (set.homes.slump * mood).exp();
        for k in 0..self.lots.len() {
            let l = &self.lots[k];
            let chance = usual * self.appeal(l.zone);
            // Lots draw by their own number, so a list in another order gives the same game.
            if l.taken.is_none() && (rng::unit(self.seed, self.month as u64, l.key, Stream::Lots) as f64) < chance {
                self.lots[k].taken = Some(self.month);
            }
        }
    }

    /// What everybody in and around the city has to spend, in units of the usual income.
    fn spending(&self) -> f64 {
        self.places.iter().zip(&self.data.zones).map(|(p, z)| p.households * z.income).sum::<f64>() + self.projects.iter().map(|q| q.now.households * self.data.zones[q.zone].income).sum::<f64>()
    }

    /// Spending that reaches each person working in the shops at a place, by trade: a Huff
    /// model, in which people choose between all the shops by size and by how long the drive is.
    fn per_worker(&self, zone: usize, at: [f64; 2]) -> [f64; NS] {
        let set = Settings::usual();
        let grown = self.places.iter().map(|z| z.jobs).sum::<f64>() / self.start.iter().map(|z| z.jobs).sum::<f64>();
        let kinds: f64 = self.data.mix.iter().sum();
        let work_all: f64 = self.places.iter().map(|z| z.jobs).sum();
        let spend_all = self.spending();
        // Longer queues at a shop make the trip longer, wherever it starts.
        let slow = |k: usize| (self.places[k].queue / self.start[k].queue - 1.0) * set.travel.start;
        let mut out = [0.0; NS];
        for (i, z) in self.data.zones.iter().enumerate() {
            let away = set.minutes(z.at, at);
            if away > set.minutes([0.0; 2], [set.travel.reach, 0.0]) {
                continue;
            }
            let mut home = self.places[i].households * z.income;
            for q in self.projects.iter().filter(|q| q.zone == i) {
                home += q.now.households * z.income;
            }
            let spend = (1.0 - set.shopping.at_work) * home + set.shopping.at_work * spend_all * self.places[i].jobs / work_all;
            for s in 0..NS {
                let want = |minutes: f64| (-minutes / set.shopping.patience[s]).exp();
                let mut choice: f64 = self.data.pull[i][s] * grown;
                for q in &self.projects {
                    let staff = q.now.shops / set.shopping.floor_per_job * self.data.mix[s] / kinds;
                    choice += staff * want(set.minutes(z.at, q.at) + slow(q.zone));
                }
                if choice > 0.0 {
                    out[s] += spend * want(away + slow(zone)) / choice;
                }
            }
        }
        out
    }
}
