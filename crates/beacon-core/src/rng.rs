//! Deterministic pseudo-random generation.
//!
//! Beacon never uses OS randomness inside the simulation. Every random choice
//! flows from the scenario seed through [`Rng`], so two runs of the same
//! scenario produce the same transmissions, collisions and trace.

/// A fast xoshiro256** generator with a splitmix64 seed expander.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    state: [u64; 4],
}

impl Rng {
    /// Create a generator from a 64-bit seed. Any seed, including zero, is
    /// valid and produces a non-degenerate stream.
    pub fn new(seed: u64) -> Self {
        let mut x = seed;
        let mut state = [0u64; 4];
        for slot in &mut state {
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            *slot = splitmix64(x);
        }
        if state == [0; 4] {
            state[0] = 1;
        }
        Self { state }
    }

    /// Next raw 64-bit value.
    pub fn next_u64(&mut self) -> u64 {
        let result = self.state[1]
            .wrapping_mul(5)
            .rotate_left(7)
            .wrapping_mul(9);
        let t = self.state[1] << 17;
        self.state[2] ^= self.state[0];
        self.state[3] ^= self.state[1];
        self.state[1] ^= self.state[2];
        self.state[0] ^= self.state[3];
        self.state[2] ^= t;
        self.state[3] = self.state[3].rotate_left(45);
        result
    }

    /// Uniform float in `[0, 1)` with 53 bits of precision.
    pub fn next_f64(&mut self) -> f64 {
        const SCALE: f64 = (1u64 << 53) as f64;
        (self.next_u64() >> 11) as f64 / SCALE
    }

    /// Uniform integer in `[0, bound)`. Returns zero when `bound` is zero.
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        ((self.next_u64() as u128 * bound as u128) >> 64) as u64
    }

    /// Uniform integer in `[low, high]`; returns `low` when the range is empty.
    pub fn range_inclusive(&mut self, low: u64, high: u64) -> u64 {
        if high <= low {
            return low;
        }
        low + self.below(high - low + 1)
    }

    /// Bernoulli trial with probability `p`, clamped into `[0, 1]`.
    pub fn chance(&mut self, p: f64) -> bool {
        if p <= 0.0 {
            return false;
        }
        if p >= 1.0 || p.is_nan() {
            return true;
        }
        self.next_f64() < p
    }

    /// Fisher-Yates shuffle. Deterministic for a fixed generator state.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        if items.len() < 2 {
            return;
        }
        for i in (1..items.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            items.swap(i, j);
        }
    }

    /// Derive an independent-looking child generator, useful for giving each
    /// traffic flow or node its own stream.
    pub fn fork(&mut self, stream: u64) -> Rng {
        let mixed = self.next_u64()
            ^ stream.wrapping_mul(0xD1B5_4A32_D192_ED03)
            ^ 0xA076_1D64_78BD_642F;
        Rng::new(mixed)
    }

    /// Stable 64-bit hash of the generator state, used only in diagnostics.
    pub fn state_hash(&self) -> u64 {
        let mut h = 0xCBF2_9CE4_8422_2325u64;
        for word in self.state {
            for byte in word.to_le_bytes() {
                h ^= byte as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01B3);
            }
        }
        h
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Mix a 64-bit value (splitmix64 finalizer) for stable identifiers and hashes.
pub fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// FNV-1a over bytes. Used for deterministic trace digests.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_is_reproducible() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        let mut c = Rng::new(43);
        let mut differs = false;
        for _ in 0..256 {
            let x = a.next_u64();
            assert_eq!(x, b.next_u64());
            differs |= x != c.next_u64();
        }
        assert!(differs);
    }

    #[test]
    fn zero_seed_is_not_degenerate() {
        let mut rng = Rng::new(0);
        let first = rng.next_u64();
        let second = rng.next_u64();
        assert_ne!(first, second);
        assert_ne!(first, 0);
    }

    #[test]
    fn bounds_are_respected() {
        let mut rng = Rng::new(7);
        for bound in 0..200u64 {
            for _ in 0..50 {
                assert!(rng.below(bound) < bound.max(1));
            }
        }
        for _ in 0..1000 {
            let v = rng.range_inclusive(5, 9);
            assert!((5..=9).contains(&v));
        }
        assert_eq!(rng.range_inclusive(4, 4), 4);
        assert_eq!(rng.range_inclusive(9, 4), 9);
    }

    #[test]
    fn floats_are_in_unit_interval() {
        let mut rng = Rng::new(99);
        for _ in 0..10_000 {
            let x = rng.next_f64();
            assert!((0.0..1.0).contains(&x));
        }
        assert!(!rng.chance(0.0));
        assert!(rng.chance(1.0));
        assert!(rng.chance(f64::NAN));
    }

    #[test]
    fn shuffle_is_a_permutation_and_seeded() {
        let mut a: Vec<u32> = (0..100).collect();
        let mut b = a.clone();
        let mut rng_a = Rng::new(11);
        let mut rng_b = Rng::new(11);
        rng_a.shuffle(&mut a);
        rng_b.shuffle(&mut b);
        assert_eq!(a, b);
        let mut sorted = a.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..100).collect::<Vec<_>>());
        assert_ne!(a, (0..100).collect::<Vec<_>>());
    }

    #[test]
    fn forks_diverge() {
        let mut root = Rng::new(5);
        let mut a = root.fork(1);
        let mut b = root.fork(2);
        let mut same = 0;
        for _ in 0..1000 {
            if a.next_u64() == b.next_u64() {
                same += 1;
            }
        }
        assert_eq!(same, 0);
        assert_ne!(Rng::new(1).state_hash(), Rng::new(2).state_hash());
    }

    #[test]
    fn hash_helpers_are_stable() {
        assert_eq!(fnv1a(b""), 0xCBF2_9CE4_8422_2325);
        assert_ne!(fnv1a(b"abc"), fnv1a(b"abd"));
        assert_ne!(mix64(1), mix64(2));
    }

    #[test]
    fn distribution_is_roughly_uniform() {
        let mut rng = Rng::new(1234);
        let mut buckets = [0u32; 16];
        for _ in 0..32_000 {
            buckets[rng.below(16) as usize] += 1;
        }
        for count in buckets {
            assert!((1500..2500).contains(&count), "bucket skew: {count}");
        }
    }
}

#[cfg(test)]
mod golden {
    use super::*;

    #[test]
    fn golden_vector_is_stable() {
        let mut rng = Rng::new(0xBEA0_0000_0000_0001);
        let values: [u64; 8] = std::array::from_fn(|_| rng.next_u64());
        assert_eq!(
            values,
            [
                4_022_007_289_590_419_823,
                16_041_571_412_581_633_284,
                1_295_198_047_427_056_514,
                16_875_450_964_375_585_557,
                556_060_179_198_290_933,
                16_071_645_388_193_851_873,
                14_553_231_310_904_149_863,
                13_789_963_427_126_019_442,
            ]
        );
        assert_eq!(rng.state_hash(), 10_928_260_369_130_560_609);
    }
}
