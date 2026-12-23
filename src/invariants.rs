//! Runtime verification. `check_invariants` runs after every tick in debug builds
//! and on demand (tests, the GUI status light, the headless runner) in release.

use crate::config::NS;
use crate::world::{Money, TowerWorld, VACANT};

#[derive(Clone, Debug, PartialEq)]
pub enum Violation {
    /// `grid[pop.suite_idx[i]] != i`: a `swap_remove` index update was missed.
    SpatialBijection { business: usize, suite: usize, grid_says: u32 },
    /// The grid points at a business row that does not exist, or the counts disagree.
    DanglingGridEntry { suite: usize, id: u32 },
    OccupancyCount { grid: usize, pop: usize },
    FloorOccupancy { floor_slot: usize, counted: u16, stored: u16 },
    /// The offices on a floor do not tile it, or an office is only partly let.
    OfficeLayout { suite: usize },
    /// A business exists in unbuilt air space.
    UnbuiltOccupied { suite: usize },
    /// A field went negative or non-finite: a bad weight or an unclamped subtraction.
    NegativeField { field: &'static str, index: usize, value: f32 },
    /// An account that may never be overdrawn is.
    NegativeAccount { account: &'static str, value: Money },
    /// Deposits held do not match what tenants have paid in.
    DepositMismatch { held: Money, booked: Money },
    /// Money was created or destroyed: `E(t) - E(0) - net external inflow != 0`.
    MoneyNotConserved { imbalance: Money },
}

impl TowerWorld {
    /// Check every structural and accounting invariant. Returns the first few violations.
    pub fn check_invariants(&self) -> Result<(), Vec<Violation>> {
        let mut bad = Vec::new();
        let mut push = |v: Violation| {
            if bad.len() < 8 {
                bad.push(v);
            }
        };

        // Spatial bijection: forall i, grid[pop.suite_idx[i]] == i.
        for i in 0..self.pop.len() {
            let suite = self.pop.suite_idx[i] as usize;
            if suite >= self.grid.len() || self.grid[suite] as usize != i {
                push(Violation::SpatialBijection { business: i, suite, grid_says: self.grid.get(suite).copied().unwrap_or(VACANT) });
            }
        }
        let mut occupied = 0usize;
        let mut per_floor = vec![0u16; self.floor_occupied.len()];
        for (suite, &id) in self.grid.iter().enumerate() {
            if id == VACANT {
                continue;
            }
            occupied += 1;
            per_floor[suite / self.suites_per_floor] += 1;
            if id as usize >= self.pop.len() {
                push(Violation::DanglingGridEntry { suite, id });
            }
            // Built-space integrity: grid[v] != VACANT implies suite_built[v].
            if !self.suite_built[suite] {
                push(Violation::UnbuiltOccupied { suite });
            }
        }
        let let_bays: usize = self.pop.suite_idx.iter().map(|&v| self.bays_of(v as usize)).sum();
        if occupied != let_bays {
            push(Violation::OccupancyCount { grid: occupied, pop: let_bays });
        }
        // Offices tile every floor: each bay points at an anchor whose span covers it, and
        // every bay of an office has the same tenant.
        for suite in 0..self.grid.len() {
            let at = self.property.anchor[suite] as usize;
            let same_floor = at / self.suites_per_floor == suite / self.suites_per_floor;
            let covered = at <= suite && suite < at + self.property.bays[at] as usize && (at == suite || self.property.bays[suite] == 0);
            if !same_floor || !covered || self.grid[at] != self.grid[suite] {
                push(Violation::OfficeLayout { suite });
            }
        }
        for (slot, (&counted, &stored)) in per_floor.iter().zip(&self.floor_occupied).enumerate() {
            if counted != stored {
                push(Violation::FloorOccupancy { floor_slot: slot, counted, stored });
            }
        }

        // Non-negativity of every continuous field.
        let fields: [(&'static str, &[f32]); 9] = [
            ("sector_demand", &self.sector_demand),
            ("sector_supply", &self.sector_supply),
            ("planned_supply", &self.planned_supply),
            ("capture", &self.capture),
            ("fill", &self.fill),
            ("floor_rent", &self.floor_rent),
            ("elevator_load", &self.elevator_load),
            ("foot_traffic", &self.foot_traffic),
            ("stigma", &self.stigma),
        ];
        for (name, data) in fields {
            if let Some((index, &value)) = data.iter().enumerate().find(|(_, v)| !(**v >= 0.0) || !v.is_finite()) {
                push(Violation::NegativeField { field: name, index, value });
            }
        }
        // Unbuilt suites must carry no field at all.
        for (suite, &built) in self.suite_built.iter().enumerate() {
            if !built {
                for s in 0..NS {
                    let j = suite * NS + s;
                    if self.sector_demand[j] != 0.0 || self.sector_supply[j] != 0.0 {
                        push(Violation::NegativeField { field: "leak into unbuilt suite", index: j, value: self.sector_demand[j].max(self.sector_supply[j]) });
                    }
                }
            }
        }

        // Accounts. Firms may not carry negative cash between ticks (they are removed instead).
        let l = &self.ledger;
        for (account, value) in [("player", l.player), ("loan", l.loan), ("landlord", l.landlord), ("vc_pool", l.vc_pool), ("households", l.households), ("deposits", l.deposits)] {
            if value < 0 {
                push(Violation::NegativeAccount { account, value });
            }
        }
        for &c in &l.clearing {
            if c < 0 {
                push(Violation::NegativeAccount { account: "clearing", value: c });
            }
        }
        if let Some(&c) = self.pop.cash_reserve.iter().find(|&&c| c < 0) {
            push(Violation::NegativeAccount { account: "business cash", value: c });
        }

        for (account, column) in [("stock", &self.pop.inventory), ("wages owed", &self.pop.payroll_due), ("rent owed", &self.pop.rent_due)] {
            if let Some(&value) = column.iter().find(|&&c| c < 0) {
                push(Violation::NegativeAccount { account, value });
            }
        }

        // Every deposit in the pot belongs to a tenant, and every workspace to the player.
        let held: Money = self.pop.lease.iter().map(|l| l.deposit).sum();
        if held != l.deposits {
            push(Violation::DepositMismatch { held, booked: l.deposits });
        }
        for w in &self.workspaces {
            let v = w.office as usize;
            if self.property.bays[v] == 0 || !self.controls(v) || !self.is_shared(v) || self.grid[v] != VACANT {
                push(Violation::OfficeLayout { suite: v });
            }
        }

        // Closed-loop monetary conservation, exact in integer cents.
        let imbalance = l.imbalance(self.firm_cash_total());
        if imbalance != 0 {
            push(Violation::MoneyNotConserved { imbalance });
        }

        if bad.is_empty() { Ok(()) } else { Err(bad) }
    }
}
