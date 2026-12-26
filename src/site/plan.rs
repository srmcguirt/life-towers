//! What the player proposes, and what it would take.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use super::lots::Ground;
use super::{Layout, usd};
use crate::config::NS;
use crate::live;
use crate::world::Money;

macro_rules! table {
    ($name:ident { $($field:ident: $t:ty),* $(,)? }) => {
        #[derive(Clone, Debug, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $(pub $field: $t),* }
    };
}

table!(Land { acres: f64, price: f64, ready: bool, old_floor_area: f64, clear_cost: f64 });
table!(Player { cash: f64, share: f64, proven: Vec<[f64; 2]>, most: f64, preferred: f64, promote: f64, standby: f64, developer_fee: f64, management_fee: f64, tax_rate: f64, gains_tax: f64 });
table!(Points { opened: i32, paid: i32, lost: i32, partner: i32, trusted: f64 });
table!(Shops { most: u32, building: f64, bay: f64, rent: f64, upstairs: f64, cost: f64, fit_out: f64, cap_rate: f64, stalls: f64 });
table!(School { most: u32, floor_area: f64, cost: f64, eligible: f64, credit: f64, credit_price: f64, extra_days: u32 });
table!(Flats { per_building: u32, size: f64, cost: f64, rent: f64, vacancy: f64, running: f64, cap_rate: f64, stalls: f64, per_month: f64 });
table!(Townhomes { row: u32, most: u32, size: f64, cost: f64, price: f64, selling: f64, per_month: f64, land_each: f64 });
table!(Works { stall: f64, works: f64, streets: f64, park: f64, soft: f64, contingency: f64, property_tax: f64, tax_per_empty_shop: f64 });
table!(LoanTerms {
    rate: f64, fee: f64, to_cost: f64, to_cost_let: f64, months: u32, extension_months: u32, extension_fee: f64, extension_to_value: f64,
    permanent_rate: f64, permanent_to_value: f64, permanent_cover: f64, permanent_years: u32,
    patience: f64, auction: f64,
});
table!(Swings {
    bottom: f64, values: f64, homes: f64, home_days: f64, home_sales: f64, flat_rent: f64, flat_empty: f64,
    shops_let: f64, shop_rent: f64, signing: f64, walk_away: f64, lending: f64, building_rate: f64, permanent_rate: f64,
});
table!(Days { selection: u32, diligence: u32, rezoning: u32, refusal: u32, design: u32, closing: u32, clearing: u32, months_by_value: Vec<[f64; 2]> });
table!(Pursuit { bid: f64, diligence: f64, rezoning: f64, meeting: f64, early_plaza: f64 });
table!(More { permits: u32, noise: f64, trees: f64, trees_support: f64, market: f64, market_support: f64, market_days: u32 });
table!(Office { name: String, jobs: f64, grant: f64, enough: f64, days: u32 });
table!(Center {
    name: String, shops: f64, days: u32, signing: f64, introductions: f64, wait: u32, trusted: f64, savings: f64,
    rent_cut: f64, lease: u32, share_cut: f64, share: f64,
});
table!(Lender { name: String, shops: f64, days: u32, loan: f64, rate: f64, years: f64, lease: u32 });
table!(Street { name: String, markets: u32, days: u32, custom: f64 });
table!(College { name: String, days: u32, lends: u32, skill: f64 });
table!(Partners {
    least: f64, kept: f64, broken: f64, others: f64, recover: f64, lasted: f64, closed: f64, word: f64, opinion: f64, rest: u32, cheaper: f64, slower: f64, warnings: Vec<u32>,
    office: Office, center: Center, lender: Lender, street: Street, college: College,
});
table!(Manager { name: String, fee: f64, haste: f64, skill: f64 });
table!(Managers { yourself: u32, waste: f64, untidy: f64, days: u32, people: Vec<Manager> });
table!(Economy { credit: f64, rent: f32, scarcity: f32, demand: f32, viewings: f32, local: [f32; NS] });

/// Everything known or assumed about a real plot (`config/sites/`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    /// Never shown. Tells the sites apart.
    pub id: String,
    pub name: String,
    pub address: String,
    /// The city's file in `data/cities/`, and the plot's latitude and longitude.
    pub city: String,
    pub at: [f64; 2],
    pub story: String,
    /// Year and month the game begins.
    pub start: (i32, u32),
    pub land: Land,
    pub player: Player,
    /// What investors make of the places the player has built before.
    pub record: Points,
    pub shops: Shops,
    pub school: School,
    pub flats: Flats,
    pub townhomes: Townhomes,
    pub site: Works,
    pub loan: LoanTerms,
    /// What booms and recessions do to property.
    pub swings: Swings,
    pub days: Days,
    pub pursuit: Pursuit,
    /// Building and improving after opening day.
    pub more: More,
    /// Who helps, and what they want for it.
    pub partners: Partners,
    /// Who looks after a place for the player, and what for.
    pub managers: Managers,
    pub economy: Economy,
    /// The ground itself, for a lot from the city map. The other sites have theirs drawn by hand.
    #[serde(default)]
    pub lot: Option<Ground>,
}

impl Site {
    /// Settings from a file of one's own.
    pub fn read(text: &str) -> Result<Site, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    pub fn deep_creek() -> &'static Site {
        static SITE: OnceLock<Site> = OnceLock::new();
        SITE.get_or_init(|| toml::from_str(DEEP_CREEK).expect("config/sites/deep-creek.toml is valid"))
    }

    /// The empty lot next to the school: the same settings, but for what its own file changes.
    pub fn corner_lot() -> &'static Site {
        static SITE: OnceLock<Site> = OnceLock::new();
        SITE.get_or_init(|| {
            let read = |text| toml::from_str::<toml::Table>(text).expect("config/sites/ holds valid files");
            let mut all = read(DEEP_CREEK);
            lay_over(&mut all, read(CORNER_LOT));
            all.try_into().expect("config/sites/corner-lot.toml is valid")
        })
    }

    /// The settings of one of the plots in [`Site::all`] as they would be in another city: the same
    /// builders and recessions, but that city's rents, prices, taxes and partners.
    pub(crate) fn moved(id: &str, city: &str) -> Option<&'static Site> {
        static KNOWN: Mutex<BTreeMap<(String, String), &Site>> = Mutex::new(BTreeMap::new());
        let base = Site::all().into_iter().find(|s| s.id == id)?;
        if base.city == city {
            return Some(base);
        }
        let Some(&(_, over)) = CITIES.iter().find(|c| c.0 == city) else {
            // A saved game can bring its own city of that name, so the name does not tell them apart.
            let found = live::named(city)?;
            return Some(KNOWN.lock().unwrap().entry((id.to_owned(), format!("{found:p}"))).or_insert_with(|| Box::leak(Box::new(base.moved_to(found).expect("it was tried when the city was opened")))));
        };
        Some(KNOWN.lock().unwrap().entry((id.to_owned(), city.to_owned())).or_insert_with(|| {
            let read = |text| toml::from_str::<toml::Table>(text).expect("config/sites/ holds valid files");
            let mut all = read(DEEP_CREEK);
            if base.id != "deep-creek" {
                lay_over(&mut all, read(CORNER_LOT));
            }
            lay_over(&mut all, read(over));
            all.insert("city".into(), city.into());
            Box::leak(Box::new(all.try_into().expect("config/sites/cities/ holds valid files")))
        }))
    }

    /// The same for a city that was made from live data: everything at that country's prices, and what is known
    /// about the city laid over it.
    pub(super) fn moved_to(&self, city: &live::Found) -> Result<Site, String> {
        let mut over = city.prices.clone();
        let level = over.remove("level").and_then(|l| l.as_float()).filter(|l| *l > 0.0).unwrap_or(1.0);
        let mut all = toml::Table::try_from(self.at_prices(level)).map_err(|e| e.to_string())?;
        lay_over(&mut all, over);
        all.insert("city".into(), city.slug.as_str().into());
        all.try_into().map_err(|e: toml::de::Error| e.to_string())
    }

    /// Every plot whose layout is drawn by hand.
    pub fn all() -> [&'static Site; 2] {
        [Site::deep_creek(), Site::corner_lot()]
    }

    /// The same plot when everything costs and earns `level` times as much.
    pub fn at_prices(&self, level: f64) -> Site {
        let mut s = self.clone();
        for price in [
            &mut s.land.price, &mut s.land.clear_cost,
            &mut s.shops.rent, &mut s.shops.upstairs, &mut s.shops.cost, &mut s.shops.fit_out,
            &mut s.school.cost,
            &mut s.flats.cost, &mut s.flats.rent,
            &mut s.townhomes.cost, &mut s.townhomes.price,
            &mut s.site.stall, &mut s.site.works, &mut s.site.park, &mut s.site.tax_per_empty_shop,
            &mut s.pursuit.bid, &mut s.pursuit.diligence, &mut s.pursuit.rezoning, &mut s.pursuit.meeting, &mut s.pursuit.early_plaza,
            &mut s.partners.office.grant, &mut s.partners.lender.loan,
            &mut s.economy.credit,
        ] {
            *price *= level;
        }
        // How long work takes goes by what it cost when the table was made.
        for step in &mut s.days.months_by_value {
            step[0] *= level;
        }
        s
    }
}

const DEEP_CREEK: &str = include_str!("../../config/sites/deep-creek.toml");
const CORNER_LOT: &str = include_str!("../../config/sites/corner-lot.toml");
/// What is different in the other cities, by the name of their file in `data/cities/`.
const CITIES: [(&str, &str); 5] = [
    ("pea-ridge-ar", include_str!("../../config/sites/cities/pea-ridge-ar.toml")),
    ("leland-nc", include_str!("../../config/sites/cities/leland-nc.toml")),
    ("palm-coast-fl", include_str!("../../config/sites/cities/palm-coast-fl.toml")),
    ("durham-nc", include_str!("../../config/sites/cities/durham-nc.toml")),
    ("auckland-nz", include_str!("../../config/sites/cities/auckland-nz.toml")),
];

pub(super) fn lay_over(under: &mut toml::Table, over: toml::Table) {
    for (key, value) in over {
        match (under.get_mut(&key), value) {
            (Some(toml::Value::Table(a)), toml::Value::Table(b)) => lay_over(a, b),
            (_, value) => drop(under.insert(key, value)),
        }
    }
}

/// Square feet in an acre.
const ACRE: f64 = 43_560.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// Restore the main school building as the market hall, instead of clearing the site.
    pub keep_school: bool,
    /// Buildings with shops, counting the market hall: 1 to 3.
    pub buildings: u32,
    /// Flats above the new shops.
    pub flats: bool,
    /// Homes to sell, in rows of six. The last row has five.
    pub townhomes: u32,
    /// Ask the city for the land for a dollar.
    pub free_land: bool,
    /// Ask the city to pay for the plaza and park.
    pub city_park: bool,
    /// Promise the first shops to local businesses rather than chains.
    pub local_first: bool,
    /// Buildings that do it the other way from `flats`, one bit each. Only buildings added after
    /// opening day can.
    pub odd: u32,
}

impl Default for Plan {
    fn default() -> Self {
        Plan { keep_school: false, buildings: 2, flats: true, townhomes: 30, free_land: false, city_park: false, local_first: true, odd: 0 }
    }
}

/// What the whole project costs, line by line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Budget {
    pub land: Money,
    pub clearing: Money,
    pub school: Money,
    pub shops: Money,
    pub flats: Money,
    pub townhomes: Money,
    /// Parking, roads, drains and power.
    pub ground: Money,
    pub park: Money,
    pub contingency: Money,
    pub soft: Money,
    pub developer_fee: Money,
    /// Interest and fees on the construction loan until the shops and homes pay their way.
    pub finance: Money,
    /// Paid by the city, and by investors who buy the historic tax credits.
    pub city: Money,
    pub credits: Money,
}

impl Budget {
    /// Every line of this one put together with the same line of another.
    fn with(&self, o: &Budget, f: fn(Money, Money) -> Money) -> Budget {
        Budget {
            land: f(self.land, o.land),
            clearing: f(self.clearing, o.clearing),
            school: f(self.school, o.school),
            shops: f(self.shops, o.shops),
            flats: f(self.flats, o.flats),
            townhomes: f(self.townhomes, o.townhomes),
            ground: f(self.ground, o.ground),
            park: f(self.park, o.park),
            contingency: f(self.contingency, o.contingency),
            soft: f(self.soft, o.soft),
            developer_fee: f(self.developer_fee, o.developer_fee),
            finance: f(self.finance, o.finance),
            city: f(self.city, o.city),
            credits: f(self.credits, o.credits),
        }
    }

    pub fn plus(&self, o: &Budget) -> Budget {
        self.with(o, |a, b| a + b)
    }

    pub fn minus(&self, o: &Budget) -> Budget {
        self.with(o, |a, b| a - b)
    }

    /// What builders are paid, before anything goes wrong.
    pub fn building(&self) -> Money {
        self.clearing + self.school + self.shops + self.flats + self.townhomes + self.ground + self.park
    }

    pub fn total(&self) -> Money {
        self.land + self.building() + self.contingency + self.soft + self.developer_fee + self.finance
    }

    /// What the player, the investors and the bank have to find between them.
    pub fn to_fund(&self) -> Money {
        self.total() - self.city - self.credits
    }

    pub fn lines(&self) -> [(&'static str, Money); 12] {
        [
            ("Land", self.land),
            ("Clearing old buildings", self.clearing),
            ("Restoring the school", self.school),
            ("Shops", self.shops),
            ("Flats", self.flats),
            ("Townhomes", self.townhomes),
            ("Parking, roads and drains", self.ground),
            ("Plaza and park", self.park),
            ("For surprises", self.contingency),
            ("Design, permits and lawyers", self.soft),
            ("Your developer's fee", self.developer_fee),
            ("Loan interest and fees", self.finance),
        ]
    }
}

impl Player {
    /// The least part of the owners' money that investors ask a player with this many points to bring.
    pub fn asks(&self, points: i32) -> f64 {
        self.proven.iter().rev().find(|p| points as f64 >= p[0]).map_or(self.share, |p| p[1])
    }
}

impl Plan {
    /// The plan people start from, or on a lot from the city map all that fits.
    pub fn first(s: &Site) -> Plan {
        if s.lot.is_some() { Plan { buildings: 3, townhomes: u32::MAX, ..Plan::default() } } else { Plan::default() }.sensible(s)
    }

    /// The nearest plan that can be built.
    pub fn sensible(mut self, s: &Site) -> Plan {
        self.keep_school &= s.school.floor_area > 0.0;
        self.flats &= s.flats.per_building > 0;
        // The city only helps with its own land.
        self.free_land &= !s.land.ready;
        self.city_park &= !s.land.ready;
        // A place for homes only has no shops at all.
        self.buildings = self.buildings.clamp(self.most_buildings(s).min(1), self.most_buildings(s));
        self.odd &= (1 << self.buildings) - 1;
        // Whole rows, but the last one is shorter. Where there are only homes, there is at least one row.
        if self.most_buildings(s) == 0 {
            self.townhomes = self.townhomes.max(s.townhomes.row);
        }
        self.townhomes = if self.townhomes >= s.townhomes.most { s.townhomes.most } else { self.townhomes / s.townhomes.row * s.townhomes.row };
        self
    }

    /// Buildings with shops that the plot has parking for.
    pub fn most_buildings(&self, s: &Site) -> u32 {
        if self.keep_school { s.school.most } else { s.shops.most }
    }

    /// Where it all goes.
    pub fn layout(&self, s: &Site) -> Layout {
        if let Some(lot) = &s.lot {
            return lot.layout(self);
        }
        if s.id == "corner-lot" { Layout::corner() } else { Layout::new(self, self.stalls(s) as usize) }
    }

    fn new_buildings(&self) -> u32 {
        self.buildings - self.keep_school as u32
    }

    pub fn flat_count(&self, s: &Site) -> u32 {
        (0..self.buildings).filter(|&b| self.flats_over(b)).count() as u32 * s.flats.per_building
    }

    /// Are there flats above the shops of this building? The school never has any.
    pub fn flats_over(&self, building: u32) -> bool {
        let school = building == 0 && self.keep_school;
        building < self.buildings && !school && self.flats != (self.odd >> building & 1 == 1)
    }

    /// This plan with one more building, with or without flats above its shops.
    pub fn with_building(mut self, flats: bool) -> Plan {
        if flats != self.flats {
            self.odd |= 1 << self.buildings;
        }
        self.buildings += 1;
        self
    }

    /// This plan with one more row of homes. The last row is shorter.
    pub fn with_row(mut self, s: &Site) -> Plan {
        self.townhomes = (self.townhomes + s.townhomes.row).min(s.townhomes.most);
        self
    }

    pub fn homes(&self, s: &Site) -> u32 {
        self.flat_count(s) + self.townhomes
    }

    /// Floors of a building that hold shops or offices to let. The school has two.
    pub fn letting_floors(&self, building: u32) -> u32 {
        if building >= self.buildings { 0 } else if building == 0 && self.keep_school { 2 } else { 1 }
    }

    /// Shops and offices, in square feet.
    pub fn floor_space(&self, s: &Site) -> f64 {
        (0..self.buildings).map(|b| self.letting_floors(b)).sum::<u32>() as f64 * s.shops.building
    }

    pub fn stalls(&self, s: &Site) -> f64 {
        (self.floor_space(s) / 1000.0 * s.shops.stalls + self.flat_count(s) as f64 * s.flats.stalls).ceil()
    }

    /// Share of the plot left as plaza, green and woodland. The homes' own streets are in `land_each`.
    pub fn open_space(&self, s: &Site) -> f64 {
        let used = self.buildings as f64 * (s.shops.building + 4000.0) + self.stalls(s) * 330.0 + self.townhomes as f64 * s.townhomes.land_each + s.site.streets;
        1.0 - used / (s.land.acres * ACRE)
    }

    /// How well it matches the city's adopted plan, 0 to 100.
    pub fn fit(&self, s: &Site) -> f64 {
        let ask = |b: bool| if b { 6.0 } else { 0.0 };
        let homes = self.homes(s) as f64;
        let score = 10.0
            + 30.0 * ((self.open_space(s) - 0.3) / 0.3).clamp(0.0, 1.0)
            + if self.keep_school { 12.0 } else if s.school.floor_area > 0.0 { -12.0 } else { 0.0 }
            + if self.buildings > 1 { 12.0 } else { 7.0 }
            + if homes > 0.0 { 8.0 } else { 0.0 }
            - ((homes - 60.0) / 4.0).max(0.0)
            + if self.local_first { 8.0 } else { 0.0 }
            - ask(self.free_land)
            - ask(self.city_park);
        score.clamp(0.0, 100.0)
    }

    /// Where the neighbors' support would settle, from 0 to 100, if nothing else happened.
    pub fn welcome(&self, s: &Site) -> f64 {
        let ask = |b: bool| if b { 3.0 } else { 0.0 };
        50.0 + if self.keep_school { 14.0 } else if s.school.floor_area > 0.0 { -8.0 } else { 0.0 } + 24.0 * (self.open_space(s) - 0.5).clamp(-0.4, 0.4) + self.local_shops()
            - ask(self.free_land)
            - ask(self.city_park)
            - (0.3 * (self.homes(s) as f64 - 45.0)).max(0.0)
    }

    /// What neighbors think of who gets the shops, if there are any.
    pub fn local_shops(&self) -> f64 {
        if self.buildings == 0 { 0.0 } else if self.local_first { 7.0 } else { -3.0 }
    }

    /// Months of building work, going by what is being spent.
    pub fn build_months(&self, s: &Site, building: Money) -> f64 {
        let millions = super::dollars(building) / 1e6;
        s.days.months_by_value.iter().find(|m| millions < m[0]).or(s.days.months_by_value.last()).map_or(18.0, |m| m[1])
    }

    pub fn budget(&self, s: &Site) -> Budget {
        let new = self.new_buildings() as f64;
        let mut b = Budget {
            land: usd(if self.free_land { 1.0 } else { s.land.price }),
            clearing: usd(s.land.clear_cost * (s.land.old_floor_area - if self.keep_school { s.school.floor_area } else { 0.0 })),
            school: usd(if self.keep_school { s.school.cost * s.school.floor_area } else { 0.0 }),
            shops: usd(new * s.shops.building * s.shops.cost + self.floor_space(s) * s.shops.fit_out),
            flats: usd(self.flat_count(s) as f64 * s.flats.size * s.flats.cost),
            townhomes: usd(self.townhomes as f64 * s.townhomes.size * s.townhomes.cost),
            ground: usd(self.stalls(s) * s.site.stall + s.site.works),
            park: usd(s.site.park),
            ..Budget::default()
        };
        let hard = b.building() as f64;
        b.contingency = (hard * s.site.contingency) as Money;
        b.soft = (hard * s.site.soft) as Money;
        b.developer_fee = (hard * s.player.developer_fee) as Money;
        b.city = if self.city_park { b.park } else { 0 };
        b.credits = (b.school as f64 * s.school.eligible * s.school.credit * s.school.credit_price) as Money;
        // The loan pays its own interest, so its size and its cost depend on each other.
        let months = self.build_months(s, b.building()) + 6.0;
        for _ in 0..4 {
            let loan = b.to_fund() as f64 * s.loan.to_cost;
            b.finance = (loan * (s.loan.fee + 0.45 * months / 12.0 * s.loan.rate)) as Money;
        }
        b
    }
}
