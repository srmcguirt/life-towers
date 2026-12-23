//! Four simple property strategies, for checking the balance of the game.

use life_towers::property::FITS;
use life_towers::{Fit, Owner, Phase, Sector, TowerWorld, credits};

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Style {
    /// Never does anything.
    Idle,
    /// Buys floors and leaves them as they are.
    Buyer,
    /// Buys as much as the bank allows, and fits out every vacant office for whoever is missing.
    Developer,
    /// Keeps debt low, fills what it has before buying more, and makes offices of two or
    /// three bays for the trades that want them.
    Careful,
}

/// The most promising work for a vacant office: which trade, and how many bays it likes.
fn best_use(w: &TowerWorld, v: usize) -> Sector {
    let (t, _, _) = w.coords(v);
    let gap = |s: &Sector| {
        let k = s.idx();
        let j = v * life_towers::NUM_SECTORS + k;
        let local = (w.sector_demand[j] - w.sector_supply[j] - w.planned_supply[j]).max(0.0);
        let remote = (w.remote_demand[t][k] - w.remote_reach[t][k] - w.remote_planned[t][k]).max(0.0);
        (local + remote) / w.cfg.sectors.birth_threshold[k] / w.cfg.property.size_min[k] as f32
    };
    Sector::ALL.into_iter().max_by(|a, b| gap(a).total_cmp(&gap(b))).unwrap()
}

/// What a player has done so far.
#[derive(Default)]
pub struct Record {
    pub works: f64,
    pub built: usize,
    pub lost: u32,
}

/// One day of play. Decisions are made every other week.
pub fn turn(w: &mut TowerWorld, style: Style, day: u64, r: &mut Record) {
    w.letting_agent = true;
    w.step();
    r.lost += w.stats.floors_foreclosed;
    if style == Style::Idle || day % 15 != 0 {
        return;
    }
    // Keep a few months of upkeep and interest, and enough to fit out an office or two.
    let p = w.portfolio();
    let buffer = (60_000.0 * 100.0 * (w.suites_per_floor as f64 / 12.0) * (w.cfg.rent.base as f64 / 14.0)) as i64 + w.interest_per_day() * 180;
    if matches!(style, Style::Developer | Style::Careful) {
        for v in 0..w.total_suites() {
            if !w.is_mine(v) || !w.lettable(v) || w.ledger.player < buffer {
                continue;
            }
            let mut want = best_use(w, v);
            if style == Style::Careful && w.cfg.property.size_min[want.idx()] < 2 {
                want = Sector::TechStartup;
            }
            let k = want.idx();
            if w.bays_of(v) < w.cfg.property.size_min[k] as usize && w.can_combine(v).is_ok() {
                r.works += w.combine(v).map_or(0.0, credits);
            } else if w.property.fit[v] == Fit::Shell && FITS.contains(&Fit::For(want)) {
                r.works += w.fit_out(v, Fit::For(want)).map_or(0.0, credits);
            } else if w.property.condition[v] < 0.5 {
                r.works += w.renovate(v).map_or(0.0, credits);
            }
        }
    }
    // Buy the floor with the best yield, borrowing what it takes, but not into a downturn.
    let full = p.let_suites as f64 >= 0.6 * p.suites as f64;
    if w.cycle.phase != Phase::Recession && (style != Style::Careful || full) {
        let pick = (0..w.floor_built.len())
            .filter(|&s| w.floor_built[s] > 0 && w.property.floor_owner[s] == Owner::Market)
            .max_by(|&a, &b| {
                let score = |s: usize| w.floor_occupied[s] as f64 / credits(w.buy_price(s)).max(1.0);
                score(a).total_cmp(&score(b))
            });
        match pick {
            Some(slot) => {
                let short = (w.buy_price(slot) + buffer - w.ledger.player).max(0);
                let safe = style != Style::Careful || (w.ledger.loan + short) as f64 <= 0.3 * (p.value + w.floor_value(slot)) as f64;
                if short <= w.credit_left() && safe {
                    w.borrow(short).unwrap();
                    w.buy_floor(slot).unwrap();
                }
            }
            None => {
                for t in 0..w.num_towers {
                    let top = (0..w.floors).take_while(|&f| w.floor_built[t * w.floors + f] > 0).count();
                    if top < w.floors && w.stats.occupancy() > 0.7 && w.ledger.player > 13 * w.build_cost(w.idx(t, top, 0)) {
                        r.built += w.build_floor(t, top).unwrap_or(0);
                    }
                }
            }
        }
    }
}
