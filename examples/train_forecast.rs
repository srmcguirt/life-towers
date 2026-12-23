//! Teach the forecasting networks from simulated businesses, and test them honestly.
//!
//!   cargo run --release --example train_forecast [cities]
//!
//! Businesses from three quarters of the cities are used for training, an eighth decide
//! when to stop, and the last eighth, never looked at before, give the scores printed. The
//! networks are written to `data/forecast.txt` only if they beat a plain logistic
//! regression on the same inputs there.

use life_towers::forecast::{INPUTS, LAYERS, WEIGHTS, run, sigmoid};
use life_towers::rng::{gauss, philox2};
use life_towers::{Fit, NUM_SECTORS, Sector, SimConfig, TowerWorld, credits};
use rayon::prelude::*;
use std::collections::HashMap;

#[derive(Clone)]
struct Case {
    x: [f32; INPUTS],
    /// Still there after one year, after three; sales and profit a year on, if there.
    y: [f32; 4],
    alive: bool,
}

struct Watched {
    since: u64,
    sector: usize,
    x: [f32; INPUTS],
    capacity: f32,
    costs: f32,
    sales: f32,
    profit: f32,
    one: bool,
}

/// Play one city with a player who owns a few floors, improves some and lets them to
/// anybody who asks, good or bad, so the networks see bad ideas as well as good ones.
fn city(seed: u64) -> Vec<(usize, Case)> {
    let mut cfg = SimConfig::default();
    cfg.world.seed = 10_000 + seed;
    cfg.property.player_initial = 9.0e6;
    let years = 24;
    let mut w = TowerWorld::settled(cfg, 900);
    for slot in [2, 4, 5, w.floors + 1, w.floors + 3] {
        let _ = w.buy_floor(slot);
    }
    let mut out = Vec::new();
    let mut watched: HashMap<u64, Watched> = HashMap::new();
    let mut known: std::collections::HashSet<u64> = w.pop.uid.iter().copied().collect();
    for day in 0..years * 365u64 {
        w.step();
        let dice = philox2(seed, day, 1, 99);
        if dice.0 % 12 == 0 && !w.applicants.is_empty() {
            let a = w.applicants[(dice.1 % w.applicants.len() as u64) as usize].uid;
            let _ = w.accept(a);
        }
        if dice.0 % 400 == 1 {
            let v = (dice.1 % w.total_suites() as u64) as usize;
            if w.controls(v) {
                let _ = if dice.1 % 3 == 0 { w.combine(v) } else { w.fit_out(v, Fit::For(Sector::from_idx((dice.1 >> 20) as usize % NUM_SECTORS))) };
            }
        }
        for i in 0..w.pop.len() {
            let uid = w.pop.uid[i];
            if w.pop.lease_days[i] != 0 || !known.insert(uid) || day > (years - 3) * 365 - 2 {
                continue;
            }
            let (v, s, lease) = (w.pop.suite_idx[i] as usize, w.pop.sector[i], w.pop.lease[i]);
            let terms = life_towers::Terms { rent: lease.rent, days: lease.ends, free_days: lease.free_until, rise: lease.rise };
            let (capacity, costs) = w.opening_plan(v, s.idx(), credits(terms.rent) as f32);
            let savings = credits(w.pop.cash_reserve[i]) as f32 / costs.max(1.0);
            let x = w.forecast_inputs(v, s, &terms, savings, &w.pop.traits(i));
            watched.insert(uid, Watched { since: day, sector: s.idx(), x, capacity, costs, sales: 0.0, profit: 0.0, one: false });
        }
        let mut done = Vec::new();
        let at: HashMap<u64, usize> = w.pop.uid.iter().enumerate().map(|(i, &u)| (u, i)).collect();
        for (&uid, c) in watched.iter_mut() {
            let age = day - c.since;
            match at.get(&uid) {
                None => done.push((uid, false)),
                Some(&i) => {
                    if (336..=365).contains(&age) {
                        c.sales += credits(w.pop.last_revenue[i]) as f32 / 30.0;
                        c.profit += credits(w.pop.last_profit[i]) as f32 / 30.0;
                    }
                    c.one |= age == 365;
                    if age == 3 * 365 {
                        done.push((uid, true));
                    }
                }
            }
        }
        done.sort_unstable();
        for (uid, three) in done {
            let c = watched.remove(&uid).unwrap();
            let y = [c.one as u8 as f32, three as u8 as f32, (c.sales / c.capacity.max(1.0)).min(6.0), (c.profit / c.costs.max(1.0)).clamp(-2.0, 3.0)];
            out.push((c.sector, Case { x: c.x, y, alive: c.one }));
        }
    }
    out
}

fn log_loss(p: f32, y: f32) -> f32 {
    let p = p.clamp(1e-4, 1.0 - 1e-4);
    -(y * p.ln() + (1.0 - y) * (1.0 - p).ln())
}

/// `(log loss at one year, at three years, mean error of sales, of profit)`.
fn score(predict: &dyn Fn(&Case) -> [f32; 4], cases: &[Case]) -> [f32; 4] {
    let mut sum = [0.0f32; 4];
    let alive = cases.iter().filter(|c| c.alive).count().max(1) as f32;
    for c in cases {
        let p = predict(c);
        sum[0] += log_loss(p[0], c.y[0]) / cases.len() as f32;
        sum[1] += log_loss(p[1], c.y[1]) / cases.len() as f32;
        if c.alive {
            sum[2] += (p[2] - c.y[2]).abs() / alive;
            sum[3] += (p[3] - c.y[3]).abs() / alive;
        }
    }
    sum
}

fn predict(w: &[f32], linear: bool, x: &[f32; INPUTS]) -> [f32; 4] {
    if linear {
        let y: Vec<f32> = w.chunks(INPUTS + 1).map(|r| r[INPUTS] + r[..INPUTS].iter().zip(x).map(|(a, b)| a * b).sum::<f32>()).collect();
        return [sigmoid(y[0]), sigmoid(y[1]), y[2], y[3]];
    }
    let mut layers = [Vec::new(), Vec::new(), Vec::new()];
    run(w, x, &mut layers);
    let y = &layers[2];
    [sigmoid(y[0]), sigmoid(y[1]), y[2], y[3]]
}

/// Gradient of the loss for one case, added into `grad`.
fn backward(w: &[f32], linear: bool, c: &Case, layers: &mut [Vec<f32>; 3], grad: &mut [f32]) {
    let out: Vec<f32> = if linear {
        let p = predict(w, true, &c.x);
        p.to_vec()
    } else {
        run(w, &c.x, layers);
        let y = &layers[2];
        vec![sigmoid(y[0]), sigmoid(y[1]), y[2], y[3]]
    };
    let on = c.alive as u8 as f32;
    // Survival by cross-entropy, sales and profit by a capped squared error.
    let mut delta = vec![out[0] - c.y[0], out[1] - c.y[1], on * (out[2] - c.y[2]).clamp(-1.0, 1.0), on * (out[3] - c.y[3]).clamp(-1.0, 1.0)];
    if linear {
        for (k, d) in delta.iter().enumerate() {
            let row = &mut grad[k * (INPUTS + 1)..(k + 1) * (INPUTS + 1)];
            for (g, x) in row.iter_mut().zip(c.x.iter().chain([&1.0])) {
                *g += d * x;
            }
        }
        return;
    }
    let starts = [0, (LAYERS[0] + 1) * LAYERS[1], (LAYERS[0] + 1) * LAYERS[1] + (LAYERS[1] + 1) * LAYERS[2]];
    for l in (0..3).rev() {
        let n_in = LAYERS[l];
        let source: &[f32] = if l == 0 { &c.x } else { &layers[l - 1] };
        let mut back = vec![0.0; n_in];
        for (k, d) in delta.iter().enumerate() {
            let at = starts[l] + k * (n_in + 1);
            for m in 0..n_in {
                grad[at + m] += d * source[m];
                back[m] += d * w[at + m];
            }
            grad[at + n_in] += d;
        }
        if l > 0 {
            for (b, h) in back.iter_mut().zip(source) {
                *b *= 1.0 - h * h;
            }
        }
        delta = back;
    }
}

/// Adam with weight decay, stopping when the validation loss stops falling.
fn train(linear: bool, train: &[Case], check: &[Case], seed: u64) -> Vec<f32> {
    let n = if linear { 4 * (INPUTS + 1) } else { WEIGHTS };
    let mut w: Vec<f32> = (0..n).map(|k| if linear { 0.0 } else { 0.25 * gauss(seed, 0, k as u64, 5) as f32 }).collect();
    let (mut m, mut v) = (vec![0.0f32; n], vec![0.0f32; n]);
    let total = |w: &[f32]| {
        let s = score(&|c| predict(w, linear, &c.x), check);
        s[0] + s[1] + 0.5 * (s[2] + s[3])
    };
    let mut best = (f32::INFINITY, w.clone());
    let (mut step, mut stale) = (0, 0);
    let mut order: Vec<usize> = (0..train.len()).collect();
    let mut layers = [Vec::new(), Vec::new(), Vec::new()];
    for epoch in 0..200u64 {
        order.sort_by_key(|&i| philox2(seed, epoch, i as u64, 3).0);
        for batch in order.chunks(64) {
            let mut grad = vec![0.0f32; n];
            for &i in batch {
                backward(&w, linear, &train[i], &mut layers, &mut grad);
            }
            step += 1;
            let (b1, b2) = (0.9f32, 0.999f32);
            for k in 0..n {
                let g = grad[k] / batch.len() as f32 + 3e-4 * w[k];
                m[k] = b1 * m[k] + (1.0 - b1) * g;
                v[k] = b2 * v[k] + (1.0 - b2) * g * g;
                w[k] -= 2e-3 * (m[k] / (1.0 - b1.powi(step))) / ((v[k] / (1.0 - b2.powi(step))).sqrt() + 1e-8);
            }
        }
        let loss = total(&w);
        if loss < best.0 - 1e-4 {
            best = (loss, w.clone());
            stale = 0;
        } else {
            stale += 1;
            if stale > 12 {
                break;
            }
        }
    }
    best.1
}

fn main() {
    let cities: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(160);
    let played: Vec<Vec<(usize, Case)>> = (0..cities).into_par_iter().map(city).collect();
    let part = |s: usize, keep: &dyn Fn(u64) -> bool| -> Vec<Case> {
        played.iter().enumerate().filter(|(k, _)| keep(*k as u64)).flat_map(|(_, c)| c.iter().filter(|c| c.0 == s).map(|c| c.1.clone())).collect()
    };
    println!("{} businesses from {cities} cities; {WEIGHTS} weights per network", played.iter().map(Vec::len).sum::<usize>());
    let results: Vec<(Vec<f32>, [f32; 2], String)> = (0..NUM_SECTORS)
        .into_par_iter()
        .map(|s| {
            let (fit, check, test) = (part(s, &|k| k % 8 < 6), part(s, &|k| k % 8 == 6), part(s, &|k| k % 8 == 7));
            let mean = |k: usize| {
                let of: Vec<&Case> = fit.iter().filter(|c| k < 2 || c.alive).collect();
                of.iter().map(|c| c.y[k]).sum::<f32>() / of.len().max(1) as f32
            };
            let means = [mean(0), mean(1), mean(2), mean(3)];
            let line = train(true, &fit, &check, 1);
            // A few starts; the validation cities choose.
            let net = (0..4u64)
                .map(|k| train(false, &fit, &check, 10 + k))
                .map(|w| (score(&|c| predict(&w, false, &c.x), &check).iter().zip([1.0, 1.0, 0.5, 0.5]).map(|(a, b)| a * b).sum::<f32>(), w))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap()
                .1;
            let (a, b, c) = (score(&|_| means, &test), score(&|c| predict(&line, true, &c.x), &test), score(&|c| predict(&net, false, &c.x), &test));
            let mut text = format!("{} ({} to learn from, {} to test on)\n", Sector::from_idx(s).name(), fit.len(), test.len());
            for (name, x) in [("averages", a), ("straight-line model", b), ("network", c)] {
                text += &format!("   {name:20} log loss 1 yr {:.3}, 3 yr {:.3}; mean error sales {:.3} of capacity, profit {:.3} of costs\n", x[0], x[1], x[2], x[3]);
            }
            text += "   forecast vs actual at one year:";
            for lo in [0.0, 0.5, 0.7, 0.8, 0.9] {
                let hi = [0.5, 0.7, 0.8, 0.9, 1.01][[0.0, 0.5, 0.7, 0.8, 0.9].iter().position(|&x| x == lo).unwrap()];
                let (mut n, mut p, mut y) = (0, 0.0, 0.0);
                for c in &test {
                    let q = predict(&net, false, &c.x)[0];
                    if (lo..hi).contains(&q) {
                        n += 1;
                        p += q;
                        y += c.y[0];
                    }
                }
                if n > 0 {
                    text += &format!("  {:.0}%/{:.0}% ({n})", 100.0 * p / n as f32, 100.0 * y / n as f32);
                }
            }
            (net, [b.iter().zip([1.0, 1.0, 0.5, 0.5]).map(|(a, b)| a * b).sum(), c.iter().zip([1.0, 1.0, 0.5, 0.5]).map(|(a, b)| a * b).sum()], text)
        })
        .collect();
    let (mut line, mut net) = (0.0, 0.0);
    for (_, s, text) in &results {
        println!("{text}");
        line += s[0] / NUM_SECTORS as f32;
        net += s[1] / NUM_SECTORS as f32;
    }
    println!("combined score on unseen cities (lower is better): straight-line {line:.4}, networks {net:.4}");
    if net < line {
        let mut text = String::from("# Written by examples/train_forecast.rs: one network per trade, one per line.\n");
        for (w, ..) in &results {
            text += &w.iter().map(|x| format!("{x:.5}")).collect::<Vec<_>>().join(" ");
            text.push('\n');
        }
        std::fs::write("data/forecast.txt", text).unwrap();
        println!("saved data/forecast.txt");
    } else {
        println!("not saved: the networks are no better than a straight line");
    }
}
