//! What land, building and rents cost in a town that nobody has looked into by hand. All of it is worked out from
//! a few known figures: what homes are worth, what builders earn and what property tax takes where the census
//! counts them, and how large the town is and how people live there elsewhere. `config/live.toml` holds the rules.

use std::fmt::Write;
use std::sync::OnceLock;

use serde::Deserialize;

use super::names::Town;
use super::{Local, Source, Sure};
use crate::city::CityData;
use crate::config::NS;

#[derive(Debug, Deserialize)]
pub(super) struct Rules {
    prices: Prices,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Prices {
    /// Dollars per square foot a year for a shop where homes are worth `worth` and `people` live, and the powers of
    /// both. The first one of `by_worth` is for cheaper places.
    rent: f64,
    worth: f64,
    by_worth: [f64; 2],
    people: f64,
    by_people: f64,
    /// Yearly return that buyers want, and how much more in poorer countries.
    cap_rate: f64,
    risk: f64,
    /// Dollars per square foot for building shops and fitting them out, and for building homes.
    shops: f64,
    fit_out: f64,
    homes: f64,
    /// How much of what builders cost is wages, and how much a fine home costs more than a plain one.
    wages: f64,
    fine: f64,
    /// Homes: square feet where one sells for `sells`, the power of that, and the least and the most.
    size: f64,
    sells: f64,
    by_price: f64,
    sizes: [f64; 2],
    /// Nobody builds new homes for less than about this.
    new: f64,
    /// Property tax on what is new, next to what people pay on average, and the least.
    tax: f64,
    least_tax: f64,
    land: Land,
    abroad: Abroad,
    /// People who work in a business of each trade, and how many of 100 businesses are of that trade.
    staff: [f64; NS],
    usual: [f64; NS],
}

/// What is left for the land when everything else is paid, and a normal profit.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Land {
    /// Of each dollar that shops are worth above what building them costs, and dollars per square foot off that.
    shops: f64,
    shops_off: f64,
    shops_least: f64,
    /// For homes, how much everything else costs next to the bare building, and the least and the most of the price.
    others: f64,
    homes: [f64; 2],
    /// Dollars per acre that nothing fits on.
    spare: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Abroad {
    /// All next to prices in the country: homes per square foot, and what a home sells for next to building it.
    homes: f64,
    sells: f64,
    /// Homes are smaller where people earn less.
    size: f64,
    by_income: f64,
    /// Everything is dearer in larger cities.
    by_people: f64,
    dearer: [f64; 2],
    tax: f64,
}

fn rules() -> &'static Prices {
    static ALL: OnceLock<Rules> = OnceLock::new();
    &ALL.get_or_init(|| toml::from_str(super::CONFIG).expect("config/live.toml is valid")).prices
}

/// No finer than anybody could know it.
fn round(v: f64, digits: i32) -> f64 {
    if v == 0.0 {
        return 0.0;
    }
    let step = 10f64.powi(v.abs().log10().floor() as i32 + 1 - digits);
    // Divided by whole steps below one, so that 0.07 stays 0.07.
    if step < 1.0 { (v / step).round() / (1.0 / step).round() } else { (v / step).round() * step }
}

/// The text of a file like those in `config/sites/cities/`, with what `config/lots.toml` holds for other cities.
pub(super) fn text(town: &Town, city: &CityData, local: &Local, credit: &str) -> String {
    let p = rules();
    let level = local.abroad.as_ref().map_or(1.0, |a| a.level);
    let builders = 1.0 - p.wages + p.wages * local.wages;
    let people = local.people.max(1000.0) / p.people;

    // Homes first: what they sell for says most about a place.
    let (price, size, cost);
    match &local.abroad {
        None => {
            price = round(if local.home < p.new { p.new * (local.home / p.new).sqrt() } else { local.home }, 3);
            size = (p.size * (price / p.sells).powf(p.by_price)).clamp(p.sizes[0], p.sizes[1]);
            cost = p.homes * builders * (price / p.sells).powf(p.fine);
        }
        Some(a) => {
            size = (p.abroad.size * (a.income / super::world::usual_income()).powf(p.abroad.by_income)).clamp(p.sizes[0] * 0.6, p.sizes[1]);
            cost = p.abroad.homes * level;
            price = round(size * cost * p.abroad.sells * dearer(p, people), 3);
        }
    }
    let rent = match &local.abroad {
        None => p.rent * (price / p.worth).powf(p.by_worth[(price > p.worth) as usize]) * people.powf(p.by_people),
        Some(_) => p.rent * level * dearer(p, people).sqrt(),
    };
    let cap_rate = p.cap_rate + p.risk * (0.8 - level).max(0.0);
    let (shops, fit_out) = (p.shops * builders * level, p.fit_out * builders * level);
    let tax = local.abroad.as_ref().map_or((local.tax * p.tax).max(p.least_tax), |_| p.abroad.tax);
    let land_shops = (p.land.shops * (rent / cap_rate - shops - fit_out) - p.land.shops_off * level).max(p.land.shops_least * level);
    let land_homes = (1.0 - p.land.others * size * cost / price).clamp(p.land.homes[0], p.land.homes[1]);

    // The busiest neighborhood for shops and cafes is what all others are compared with.
    let busy = |z: &&crate::city::Zone| (z.jobs[0] + z.jobs[3]) / z.km2.max(0.5).sqrt();
    let best = city.zones.iter().filter(|z| z.inside).max_by(|a, b| busy(a).total_cmp(&busy(b))).expect("a city has neighborhoods");
    let at = super::shape::Flat { middle: city.middle }.back(best.at);
    let count: Vec<f64> = (0..NS).map(|s| super::whole(&city.zones, |z| z.jobs[s]) / p.staff[s]).collect();
    let all: f64 = count.iter().sum::<f64>().max(1e-9);
    let mix: Vec<String> = (0..NS).map(|s| format!("{}", ((50.0 * count[s] / all + p.usual[s] / 2.0).round()).max(1.0))).collect();

    let abroad = local.abroad.is_some();
    let place = &town.name;
    let mut out = String::new();
    let mut line = |s: String| writeln!(out, "{s}").expect("a text takes any line");
    line(format!("# {}: prices that the game worked out by itself. All of them are estimates, and nobody has", town.full()));
    line("# asked for or offered any of this. `config/live.toml` in the game's source says how it is done.\n".into());
    line(format!("at = [{:.4}, {:.4}]      # where the most people work in shops and cafes", at[1], at[0]));
    line(format!("level = {level}      # what things cost there, next to the United States"));
    if let Some(a) = &local.abroad {
        line(format!("\n[player]\ntax_rate = {t}      # what companies pay there\ngains_tax = {t}", t = a.tax));
    }
    line(format!("\n[shops]\nrent = {:.1}\ncost = {}\nfit_out = {}\ncap_rate = {}", round(rent, 3), round(shops, 3), round(fit_out, 2), round(cap_rate, 3)));
    line(format!("\n[townhomes]\nsize = {}\ncost = {}\nprice = {price}", round(size, 2), round(cost, 3)));
    line(format!("\n[site]\nproperty_tax = {}", round(tax, 3)));
    line(format!("\n[economy]\ncredit = {}\nlocal = [{}]      # businesses by trade, of about 100", round(20.0 * round(rent, 3) / 35.0, 4), mix.join(", ")));
    let partners = [
        ("office", format!("{place}'s economic development office")),
        ("center", if abroad { "the local advice center for small businesses" } else { "the Small Business Development Center" }.to_owned()),
        ("lender", "a community lender".to_owned()),
        ("street", "the local business association".to_owned()),
        ("college", if abroad { "the local college" } else { "the community college" }.to_owned()),
    ];
    for (who, name) in partners {
        line(format!("\n[partners.{who}]\nname = {}", toml::Value::from(name)));
    }
    let note = match &local.abroad {
        Some(a) if a.money != "$" => format!("Prices are estimates, in US dollars. A dollar is about {} {}.", a.money.trim(), round(a.rate, 3)),
        _ => "Prices here are estimates.".to_owned(),
    };
    line(format!("\n[lots]\ncredit = {}\nnote = {}", toml::Value::from(credit), toml::Value::from(note)));
    line(format!("land = {{ shops = {}, homes = {}, spare = {} }}", round(land_shops, 2), round(land_homes, 2), round(p.land.spare * level * (price / (p.sells * level)).max(0.3), 2)));
    if level != 1.0 {
        line(format!("work = {{ per_acre = {}, least = {}, patio = {} }}", round(200_000.0 * level, 2), round(60_000.0 * level, 2), round(20_000.0 * level, 2)));
    }
    out
}

fn dearer(p: &Prices, people: f64) -> f64 {
    people.powf(p.abroad.by_people).clamp(p.abroad.dearer[0], p.abroad.dearer[1])
}

/// Where the prices come from, for the player.
pub(super) fn sources(local: &Local) -> Vec<Source> {
    match &local.abroad {
        None => vec![Source::new("Rents and land prices", "Worked out from what homes are worth and what builders earn", Sure::Guess)],
        Some(_) => vec![Source::new("Prices, rents and land", "Worked out from what things cost in the country (World Bank) and the size of the town", Sure::Guess)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::Site;

    /// Somebody looked up the prices in five US cities. The rules have to come near them from nothing but the census.
    #[test]
    fn prices_come_near_those_that_were_looked_up_by_hand() {
        // What homes are worth and what part of that the property tax is (American Community Survey 2019-23), and
        // builders' pay next to the whole country (Bureau of Labor Statistics, which keeps it to itself in Durham).
        // The tax is the least certain: in Florida new owners pay almost twice as much as old ones.
        for (slug, home, tax, wages) in [("pea-ridge-ar", 297_500.0, 0.0046, 0.80), ("leland-nc", 398_900.0, 0.0061, 0.83), ("palm-coast-fl", 350_800.0, 0.0075, 0.70), ("chesapeake-va", 378_400.0, 0.0082, 0.94), ("durham-nc", 392_800.0, 0.0083, 1.0)] {
            let city = CityData::named(slug).unwrap();
            let local = Local { home, tax, wages, people: super::super::whole(&city.zones, |z| z.people), abroad: None };
            let all: toml::Table = toml::from_str(&text(&Town { name: city.name.clone(), ..Default::default() }, city, &local, "nobody")).unwrap();
            let hand = toml::Table::try_from(Site::moved("deep-creek", slug).unwrap()).unwrap();
            for (part, what, most) in [("shops", "rent", 1.2), ("shops", "cost", 1.15), ("shops", "fit_out", 1.2), ("shops", "cap_rate", 1.1), ("townhomes", "price", 1.1), ("townhomes", "cost", 1.15), ("townhomes", "size", 1.2), ("site", "property_tax", 2.0)] {
                let [here, there] = [&all, &hand].map(|t| t[part][what].as_float().or(t[part][what].as_integer().map(|v| v as f64)).unwrap());
                assert!((here / there).ln().abs() < f64::ln(most), "{slug}: {what} is {here}, and by hand it was {there}");
            }
        }
    }

    #[test]
    fn figures_are_no_finer_than_anybody_knows_them() {
        assert_eq!([round(0.0712, 2), round(1234.0, 2), round(36.68, 3), round(0.0, 3), round(-1234.0, 1)], [0.071, 1200.0, 36.7, 0.0, -1000.0]);
    }
}
