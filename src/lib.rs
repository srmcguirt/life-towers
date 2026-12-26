//! Life Towers: a need-driven city tower business cellular automaton.
//!
//! Office suites are permanent structure; the businesses occupying them are born,
//! settle into equilibrium and collapse through local Game-of-Life-style rules
//! coupled to demand, supply, rent and travel-time fields. One tick is one day.
//!
//! The simulation core in this library has no GUI dependency. See [`tick`] for the
//! four-phase update and [`invariants`] for the runtime checks.

pub mod career;
pub mod city;
pub mod config;
pub mod evolve;
pub mod fields;
pub mod forecast;
pub mod history;
pub mod invariants;
pub mod lease;
pub mod live;
pub mod people;
pub mod property;
pub mod rng;
pub mod shared;
pub mod site;
pub mod sources;
pub mod stats;
pub mod tick;
pub mod world;

pub use career::{Career, City, Place};
pub use config::{CycleSource, NUM_SECTORS, SimConfig};
pub use evolve::{Lesson, Lineage};
pub use forecast::Forecast;
pub use history::{Cycle, Date, History, Phase};
pub use lease::{Answer, Applicant, HeadLease, Kind, Lease, Renewal, Terms, business_name};
pub use property::{Fit, Owner, Portfolio};
pub use shared::Workspace;
pub use stats::TickStats;
pub use world::{ActionError, BusinessId, BusinessSoA, Ledger, Money, Health, Sector, TowerWorld, Traits, VACANT, cents, credits};
