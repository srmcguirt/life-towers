//! Stateless counter-based randomness.
//!
//! Every stochastic decision in the simulation is a pure function of
//! `(seed, tick, entity id, stream)`. There is no generator state to share, so
//! the result is identical no matter how Rayon schedules the work.
//!
//! The mixer is the Philox-2x64 bijection (ten rounds of multiply-high/low with a
//! Weyl-sequence key schedule). It follows the published construction but has not
//! been checked against the Random123 test vectors, so treat it as "Philox-style".

const PHILOX_M: u64 = 0xD2B7_4407_B1CE_6E93;
const PHILOX_W: u64 = 0x9E37_79B9_7F4A_7C15;

/// Independent random streams, so one entity can draw several unrelated numbers per tick.
#[derive(Copy, Clone, Debug)]
#[repr(u64)]
pub enum Stream {
    Noise = 1,
    Founding = 2,
    TieBreak = 3,
    Relocate = 4,
    Mutate = 5,
    Shock = 6,
    Condition = 7,
    History = 8,
    People = 9,
    Lease = 10,
    Shared = 11,
    Learn = 12,
    Prudence = 13,
    Council = 14,
    Lots = 15,
}

#[inline]
pub fn philox2(seed: u64, tick: u64, id: u64, stream: u64) -> (u64, u64) {
    let mut c0 = tick;
    let mut c1 = id;
    let mut key = seed ^ stream.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    for _ in 0..10 {
        let p = (c0 as u128) * (PHILOX_M as u128);
        let hi = (p >> 64) as u64;
        let lo = p as u64;
        c0 = hi ^ key ^ c1;
        c1 = lo;
        key = key.wrapping_add(PHILOX_W);
    }
    (c0, c1)
}

#[inline]
pub fn philox_hash(seed: u64, tick: u64, id: u64, stream: Stream) -> u64 {
    philox2(seed, tick, id, stream as u64).0
}

/// Uniform in `[0, 1)`.
#[inline]
pub fn unit(seed: u64, tick: u64, id: u64, stream: Stream) -> f32 {
    (philox_hash(seed, tick, id, stream) >> 40) as f32 * (1.0 / (1u64 << 24) as f32)
}

/// Uniform in `[-1, 1)`.
#[inline]
pub fn signed_unit(seed: u64, tick: u64, id: u64, stream: Stream) -> f32 {
    2.0 * unit(seed, tick, id, stream) - 1.0
}

/// Standard normal via Box-Muller on the two Philox output words.
pub fn gauss(seed: u64, tick: u64, id: u64, stream: u64) -> f64 {
    let (a, b) = philox2(seed, tick, id, stream);
    let u1 = ((a >> 11) as f64 + 1.0) * (1.0 / (1u64 << 53) as f64); // (0, 1]
    let u2 = (b >> 11) as f64 * (1.0 / (1u64 << 53) as f64);
    (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_and_sensitive_to_every_input() {
        let base = philox_hash(1, 2, 3, Stream::Noise);
        assert_eq!(base, philox_hash(1, 2, 3, Stream::Noise));
        assert_ne!(base, philox_hash(2, 2, 3, Stream::Noise));
        assert_ne!(base, philox_hash(1, 3, 3, Stream::Noise));
        assert_ne!(base, philox_hash(1, 2, 4, Stream::Noise));
        assert_ne!(base, philox_hash(1, 2, 3, Stream::Founding));
    }

    #[test]
    fn unit_is_roughly_uniform() {
        let n = 20_000;
        let mut sum = 0.0f64;
        for i in 0..n {
            let u = unit(7, 11, i, Stream::Founding);
            assert!((0.0..1.0).contains(&u));
            sum += u as f64;
        }
        assert!((sum / n as f64 - 0.5).abs() < 0.01);
    }

    #[test]
    fn gauss_has_unit_variance() {
        let n = 20_000;
        let (mut s, mut s2) = (0.0, 0.0);
        for i in 0..n {
            let g = gauss(3, 5, i, Stream::Mutate as u64);
            s += g;
            s2 += g * g;
        }
        let mean = s / n as f64;
        let var = s2 / n as f64 - mean * mean;
        assert!(mean.abs() < 0.03, "mean {mean}");
        assert!((var - 1.0).abs() < 0.05, "var {var}");
    }
}
