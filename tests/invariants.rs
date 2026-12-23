//! The runtime verification suite from the handover spec, run as integration tests.

use life_towers::{CycleSource, NUM_SECTORS, Owner, Sector, SimConfig, TowerWorld, VACANT};

fn fingerprint(world: &TowerWorld) -> u64 {
    // FNV-1a over everything that defines the state of the city.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |x: u64| {
        for b in x.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
    };
    for &g in &world.grid {
        eat(g as u64);
    }
    let p = &world.pop;
    for i in 0..p.len() {
        eat(p.suite_idx[i] as u64);
        eat(p.sector[i] as u64);
        eat(p.cash_reserve[i] as u64);
        eat(p.headcount[i] as u64);
        eat(p.days_open[i] as u64);
        eat(p.inventory[i] as u64);
        eat(p.rent_due[i] as u64);
        eat(p.payroll_due[i] as u64);
        eat(p.efficiency[i].to_bits() as u64);
        eat(p.capacity_factor[i].to_bits() as u64);
        eat(p.rent_tolerance[i].to_bits() as u64);
    }
    for v in world.sector_demand.iter().chain(&world.sector_supply).chain(&world.fill) {
        eat(v.to_bits() as u64);
    }
    for v in 0..world.total_suites() {
        eat(world.property.anchor[v] as u64);
        eat(world.property.condition[v].to_bits() as u64);
        eat(world.property.works[v] as u64);
    }
    eat(world.ledger.player as u64);
    eat(world.ledger.loan as u64);
    eat(world.ledger.landlord as u64);
    eat(world.ledger.vc_pool as u64);
    eat(world.ledger.households as u64);
    eat(world.ledger.external_in as u64);
    eat(world.ledger.external_out as u64);
    h
}

#[test]
fn invariants_hold_every_tick_and_the_ecosystem_is_alive() {
    let mut world = TowerWorld::new(SimConfig::default());
    let (mut births, mut deaths) = (0u32, 0u32);
    for _ in 0..1500 {
        world.step();
        world.check_invariants().unwrap_or_else(|v| panic!("tick {}: {v:?}", world.tick));
        births += world.stats.births.iter().sum::<u32>();
        deaths += world.stats.deaths.iter().sum::<u32>();
    }
    assert!(births > 50, "only {births} businesses were ever founded");
    assert!(deaths > 10, "only {deaths} businesses ever failed: no turnover");
    for k in 0..NUM_SECTORS {
        assert!(world.stats.firms[k] > 0, "{} died out", Sector::from_idx(k).name());
    }
    let occ = world.stats.occupancy();
    assert!((0.15..0.9).contains(&occ), "occupancy {occ} is outside the calibrated band");
}

#[test]
fn bit_identical_across_thread_counts() {
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            let mut world = TowerWorld::new(SimConfig::default());
            let mut prints = Vec::new();
            for tick in 0..720 {
                world.step();
                if tick % 120 == 119 {
                    prints.push(fingerprint(&world));
                }
            }
            prints
        })
    };
    let single = run(1);
    assert_eq!(single, run(2));
    assert_eq!(single, run(7));
}

#[test]
fn same_seed_same_city_different_seed_different_city() {
    let run = |seed: u64| {
        let mut cfg = SimConfig::default();
        cfg.world.seed = seed;
        let mut world = TowerWorld::new(cfg);
        world.run(400);
        fingerprint(&world)
    };
    assert_eq!(run(1), run(1));
    assert_ne!(run(1), run(2));
}

#[test]
fn money_is_conserved_through_every_player_action() {
    let mut cfg = SimConfig::default();
    cfg.property.player_initial = 1.0e7;
    let mut world = TowerWorld::new(cfg);
    let balanced = |w: &TowerWorld, what: &str| {
        assert_eq!(w.ledger.imbalance(w.firm_cash_total()), 0, "money leaked after {what}");
        w.check_invariants().unwrap_or_else(|v| panic!("after {what}: {v:?}"));
    };
    balanced(&world, "creation");

    // Build one floor above the pre-built stack in tower 0.
    let top = (0..world.floors).take_while(|&f| world.suite_built[world.idx(0, f, 0)]).count();
    let before = world.ledger.player;
    let built = world.build_floor(0, top).expect("the player can afford one floor");
    assert_eq!(built, world.suites_per_floor);
    assert!(world.ledger.player < before);
    assert_eq!(world.owner_of(world.idx(0, top, 0)), Owner::Player, "whoever starts a floor owns it");
    balanced(&world, "build_floor");

    // Cannot build in mid-air, on top of built space, or without funds.
    assert!(world.build_suite(world.idx(0, top + 2, 0)).is_err());
    assert!(world.build_suite(world.idx(0, 0, 0)).is_err());
    world.ledger.external_out += world.ledger.player; // spend it all elsewhere
    world.ledger.player = 0;
    assert!(world.build_suite(world.idx(0, top + 1, 0)).is_err());
    balanced(&world, "refused builds");

    world.sandbox = true;
    world.build_suite(world.idx(0, top + 1, 0)).expect("sandbox builds for free");
    world.add_elevator_car(0).expect("sandbox elevator");
    balanced(&world, "sandbox build");

    let suite = world.idx(0, top, 3);
    assert!(world.seed_business(suite, Sector::FinanceLaw).is_err(), "the builders are still in");
    world.run(world.cfg.property.build_days as u64);
    if world.business_at(suite).is_some() {
        world.evict(suite).unwrap();
    }
    world.seed_business(suite, Sector::FinanceLaw).expect("seed tenant");
    assert!(world.seed_business(suite, Sector::TechStartup).is_err(), "suite is taken");
    balanced(&world, "seed_business");

    world.run(400);
    balanced(&world, "400 days");

    // Evict everyone, one by one: stresses swap_remove bookkeeping.
    while let Some(suite) = world.grid.iter().position(|&g| g != VACANT) {
        world.evict(suite).unwrap();
        balanced(&world, "evict");
    }
    assert!(world.pop.is_empty());
    world.run(120);
    balanced(&world, "regrowth after mass eviction");
    assert!(!world.pop.is_empty(), "the city should refound itself from external demand");
}

#[test]
fn recession_shrinks_the_city_and_recovery_regrows_it() {
    let mut cfg = SimConfig::default();
    cfg.macro_cycle.source = CycleSource::Wave;
    cfg.macro_cycle.amplitude = 0.0;
    let mut world = TowerWorld::new(cfg);
    world.run(900);
    let boom = world.stats.total_heads();
    world.demand_shock = [0.3; NUM_SECTORS];
    world.run(500);
    let bust = world.stats.total_heads();
    world.demand_shock = [1.0; NUM_SECTORS];
    world.run(900);
    let recovery = world.stats.total_heads();
    world.check_invariants().unwrap();
    assert!((bust as f32) < 0.6 * boom as f32, "boom {boom} -> bust {bust}");
    assert!((recovery as f32) > 1.5 * bust as f32, "bust {bust} -> recovery {recovery}");
}

/// Mirrored twin towers with identical inflows must produce identical aggregate
/// statistics: any directional bias in the travel sweeps, the rationing or the auction
/// would show up as a difference.
#[test]
fn mirrored_twin_towers_evolve_identically() {
    let mut cfg = SimConfig::default();
    cfg.world.towers = 2;
    cfg.world.floors = 9;
    cfg.world.suites_per_floor = 9; // odd, so the elevator core is its own mirror image
    cfg.world.initial_built_floors = vec![0];
    // Randomness keyed on firm identity is switched off; randomness keyed on suites
    // (founder lottery, tie-breaks, trait mutation) stays on and is mirrored below.
    cfg.market.noise = 0.0;
    cfg.firm.relocation = false;
    cfg.finance.vc_initial = 1.0e8;
    cfg.finance.vc_cap = 1.0e8;
    let mut world = TowerWorld::new(cfg);
    world.sandbox = true;

    // A deliberately lopsided tower, and its mirror image next door.
    let s = world.suites_per_floor;
    let footprint = |floor: usize, x: usize| match floor {
        0..=4 => x < 8,
        5 | 6 => x < 5,
        _ => x < 2,
    };
    for floor in 0..world.floors {
        for x in 0..s {
            if footprint(floor, x) {
                world.build_suite(world.idx(0, floor, x)).unwrap();
                world.build_suite(world.idx(1, floor, s - 1 - x)).unwrap();
            }
        }
    }
    assert_eq!(world.tower_built[0], world.tower_built[1]);
    // Whoever builds a floor owns it, and nobody moves into the player's space uninvited.
    world.property.floor_owner.fill(life_towers::Owner::Market);
    // Give each suite of the right-hand tower the random stream of its mirror image.
    for floor in 0..world.floors {
        for x in 0..s {
            let (left, right) = (world.idx(0, floor, x), world.idx(1, floor, s - 1 - x));
            world.suite_key[right] = world.suite_key[left];
        }
    }

    let census = |w: &TowerWorld, tower: usize| {
        let mut firms = [0u32; NUM_SECTORS];
        let (mut heads, mut cash) = (0u64, 0i64);
        for i in 0..w.pop.len() {
            let (t, _, _) = w.coords(w.pop.suite_idx[i] as usize);
            if t == tower {
                firms[w.pop.sector[i].idx()] += 1;
                heads += w.pop.headcount[i] as u64;
                cash += w.pop.cash_reserve[i];
            }
        }
        (firms, heads, cash)
    };
    let mut peak = 0;
    for _ in 0..1200 {
        world.step();
        let (left, right) = (census(&world, 0), census(&world, 1));
        assert_eq!(left, right, "towers diverged at tick {}", world.tick);
        // Stronger: the occupancy pattern itself is a mirror image.
        for floor in 0..world.floors {
            for x in 0..s {
                let a = world.business_at(world.idx(0, floor, x)).map(|i| world.pop.sector[i]);
                let b = world.business_at(world.idx(1, floor, s - 1 - x)).map(|i| world.pop.sector[i]);
                assert_eq!(a, b, "tick {} floor {floor} suite {x}", world.tick);
            }
        }
        peak = peak.max(world.pop.len());
    }
    assert!(peak > 20, "the test city never grew (peak {peak} firms)");
}

#[test]
fn config_round_trips_through_toml() {
    let cfg = SimConfig::default();
    let text = cfg.to_toml();
    let back = SimConfig::from_toml(&text).expect("serialised config parses");
    assert_eq!(cfg, back);
}

#[test]
fn absurd_travel_settings_are_clamped_and_stay_stable() {
    let mut cfg = SimConfig::default();
    cfg.travel.walk_minutes_per_suite = -4.0;
    cfg.travel.stairs_minutes_per_floor = 0.0;
    cfg.travel.staff_trips = 1.0e9;
    cfg.sectors.patience_minutes = [0.0; NUM_SECTORS];
    let mut world = TowerWorld::new(cfg);
    for _ in 0..200 {
        world.step();
        world.check_invariants().unwrap();
    }
}

/// A three-tower city built to full height, so that nearly everyone needs the elevator.
fn tall_city(cars: u32, ride_minutes_per_floor: f32) -> TowerWorld {
    let mut cfg = SimConfig::default();
    cfg.world.initial_built_floors = vec![24];
    cfg.elevator.initial_cars = cars;
    cfg.elevator.floors_per_car = 0;
    cfg.travel.ride_minutes_per_floor = ride_minutes_per_floor;
    TowerWorld::new(cfg)
}

#[test]
fn elevator_speed_and_cars_change_travel_time_and_trade() {
    // The same suite, before anyone moves in.
    let trip = |w: &TowerWorld| w.minutes_from_street(w.idx(0, 20, 0));
    assert!(trip(&tall_city(2, 0.06)) < trip(&tall_city(2, 0.2)), "a slower ride must take longer");
    assert!(trip(&tall_city(6, 0.06)) < trip(&tall_city(2, 0.06)), "more cars must shorten the wait");

    // Staff who spend longer getting upstairs have less of the day left to work.
    let share = |w: &TowerWorld| w.productive_share(w.idx(0, 20, 0), Sector::TechStartup.idx());
    assert!(share(&tall_city(2, 0.2)) < share(&tall_city(2, 0.06)));

    // Where everybody has to queue for the elevator, fewer people can make a living upstairs.
    let upstairs = |mut w: TowerWorld| {
        w.run(1500);
        let staff: u32 = (0..w.pop.len()).filter(|&i| w.coords(w.pop.suite_idx[i] as usize).1 > 0).map(|i| w.pop.headcount[i] as u32).sum();
        (staff, w.stats.max_wait)
    };
    let (many, short_wait) = upstairs(tall_city(6, 0.06));
    let (few, long_wait) = upstairs(tall_city(1, 0.06));
    println!("waits {short_wait} vs {long_wait} min, staff upstairs {many} with six cars, {few} with one");
    assert!(long_wait > 2.0 * short_wait, "waits {short_wait} vs {long_wait}");
    assert!(many as f32 > 1.3 * few as f32, "staff upstairs: {many} with six cars, {few} with one");
}

#[test]
fn a_new_business_fits_out_before_it_sells_and_then_pays_its_bills_on_schedule() {
    let mut cfg = SimConfig::default();
    cfg.birth.founding_rate = 0.0; // only the tenant we place
    cfg.firm.shock_chance = 0.0;
    let mut world = TowerWorld::new(cfg.clone());
    let cafe = Sector::AmenityCafe;
    let suite = world.idx(0, 0, 4);
    world.seed_business(suite, cafe).unwrap();
    let seed = life_towers::cents(cfg.sectors.seed_capital[cafe.idx()] as f64);
    let after_fitout = world.pop.cash_reserve[0];
    assert!(after_fitout < seed, "the fit-out and opening stock cost money");
    assert!(world.pop.inventory[0] > 0);

    let fitout = cfg.sectors.fitout_days[cafe.idx()] as u32;
    let mut rent_bills = 0;
    let mut paydays = 0;
    for day in 1..=120u32 {
        world.step();
        world.check_invariants().unwrap();
        let s = &world.stats;
        if day <= fitout {
            assert_eq!(world.pop.last_revenue[0], 0, "sold something on fit-out day {day}");
            assert_eq!(s.wages_paid, 0);
        }
        if day == fitout + 1 {
            assert!(world.pop.last_revenue[0] > 0, "open for business on day {day}");
        }
        assert_eq!(s.rent_paid > 0, day % cfg.firm.rent_every == 0, "rent on day {day}");
        let trading_day = day.saturating_sub(fitout);
        assert_eq!(s.wages_paid > 0, trading_day > 0 && trading_day % cfg.firm.payday_every == 0, "wages on day {day}");
        rent_bills += (s.rent_paid > 0) as u32;
        paydays += (s.wages_paid > 0) as u32;
    }
    assert_eq!((rent_bills, paydays), (4, (120 - fitout) / cfg.firm.payday_every));
}

#[test]
fn sales_cannot_exceed_the_stock_on_the_shelf() {
    let mut cfg = SimConfig::default();
    cfg.birth.founding_rate = 0.0;
    cfg.sectors.fitout_days = [0; NUM_SECTORS];
    let retail = Sector::RetailLobby;
    let mut world = TowerWorld::new(cfg.clone());
    let suite = world.idx(0, 0, 4);
    world.seed_business(suite, retail).unwrap();
    world.step();
    let stocked = world.pop.last_revenue[0];
    // Empty most of the shelf and all of the till: no goods, and no money to reorder.
    world.pop.inventory[0] = 1000;
    world.ledger.external_out += world.pop.cash_reserve[0];
    world.pop.cash_reserve[0] = 0;
    world.step();
    let most = (1000.0 / cfg.sectors.cogs_share[retail.idx()] as f64).ceil() as i64 + 1;
    assert!(world.pop.is_empty() || world.pop.last_revenue[0] <= most);
    assert!(stocked > most, "the test needs a shop that normally sells more than this");
}

/// The same city, twice, identical until day 700. In one of them every business then
/// loses most of its savings overnight. Nothing else differs, so any extra failures
/// are caused by not having saved.
#[test]
fn businesses_without_savings_are_more_likely_to_fail() {
    let failures = |keep_days: Option<f32>| {
        let mut world = TowerWorld::new(SimConfig::default());
        world.run(700);
        if let Some(days) = keep_days {
            for i in 0..world.pop.len() {
                let p = &mut world.pop;
                let keep = p.payroll_due[i] + p.rent_due[i] + (p.burn[i] as f32 * days) as i64;
                let lost = (p.cash_reserve[i] - keep).max(0);
                p.cash_reserve[i] -= lost;
                world.ledger.external_out += lost;
            }
        }
        let watched: std::collections::HashSet<u64> = world.pop.uid.iter().copied().collect();
        world.run(180);
        world.check_invariants().unwrap();
        let left = world.pop.uid.iter().filter(|u| watched.contains(u)).count();
        (watched.len() - left) as f32 / watched.len() as f32
    };
    let with_savings = failures(None);
    let without = failures(Some(5.0));
    println!("failed within 180 days: {:.0}% with savings, {:.0}% without", 100.0 * with_savings, 100.0 * without);
    assert!(without > 1.5 * with_savings, "{with_savings} with savings, {without} without");
}
