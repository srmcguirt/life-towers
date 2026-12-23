//! Reference benchmark: one tick of the 10-tower, 100-floor, 20-suite city (20,000 suites).
//!
//!   cargo bench

use criterion::{Criterion, criterion_group, criterion_main};
use life_towers::{SimConfig, TowerWorld};

fn bench_step(c: &mut Criterion) {
    // The default three-tower city.
    let mut small = TowerWorld::new(SimConfig::default());
    small.run(1200);
    c.bench_function("step/default_city_864_suites", |b| b.iter(|| small.step()));

    // The spec's reference city, warmed up until the towers have filled.
    let mut big = TowerWorld::new(SimConfig::benchmark_city());
    big.run(1800);
    big.check_invariants().expect("invariants hold after warm-up");
    eprintln!(
        "benchmark city: {} suites, {} businesses ({:.0}% occupied), {} employees",
        big.total_suites(),
        big.pop.len(),
        100.0 * big.stats.occupancy(),
        big.stats.total_heads()
    );
    c.bench_function("step/reference_city_20000_suites", |b| b.iter(|| big.step()));
    big.check_invariants().expect("invariants hold after the benchmark");
}

criterion_group!(benches, bench_step);
criterion_main!(benches);
