//! Real places. A development on an actual plot of land, with the companies, approvals,
//! loans, taxes and waiting that go with one.
//!
//! * [`plan`] - what the player proposes to build, what it costs, and what the city makes of it
//! * [`venture`] - the project from first bid to sale, and everybody's money
//! * [`partners`] - local partners, who help and want a promise kept by a date
//! * [`owners`] - new owners they bring to the shops, and the deals to offer them
//! * [`managers`] - people who look after a place for the player, for a share of its rent
//! * [`village`] - the project joined to the simulation, whose businesses rent its shops
//! * [`holding`] - the player's company, which can own several projects at once
//! * [`jobs`] - buildings that the player puts up for other companies, for a fee and a contract
//! * [`record`] - what the player has built before, and what investors ask of them for it
//! * [`layout`] - where the buildings, roads, parking and sidewalks of a plan go on the plot
//! * [`lots`] - any empty lot of a city as a place to build
//! * [`around`] - the real surroundings of an empty lot, downloaded once with [`overture`] and kept
//! * [`saved`] - a whole game as a file, and back
//! * [`map`] - streets, buildings, trees and water around the plot, as they really are
//!
//! Money here is in cents of a US dollar.

pub mod around;
pub mod holding;
pub mod jobs;
pub mod layout;
pub mod lots;
pub mod managers;
pub mod map;
pub mod overture;
pub mod owners;
pub mod partners;
pub mod plan;
pub mod record;
pub mod saved;
pub mod venture;
pub mod village;

pub use holding::Holding;
pub use jobs::{Contract, Job, JobOdds, Jobs, Offer};
pub use layout::Layout;
pub use owners::Deal;
pub use partners::Who;
pub use plan::{Budget, Plan, Site};
pub use record::Record;
pub use venture::{Account, Outlook, SlumpOdds, Stage, Venture};
pub use village::{Village, Work};

use crate::world::Money;

pub fn usd(dollars: f64) -> Money {
    (dollars * 100.0).round() as Money
}

pub fn dollars(m: Money) -> f64 {
    m as f64 / 100.0
}

/// `$1,234,567`
pub fn money(m: Money) -> String {
    let digits = format!("{:.0}", dollars(m).abs());
    let mut out = String::from(if m < -50 { "-$" } else { "$" });
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
