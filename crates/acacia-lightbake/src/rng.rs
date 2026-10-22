//! The bake's random numbers: PCG32 streams keyed by seed, probe and sample,
//! so a path's numbers never depend on which thread traces it.

const MULTIPLIER: u64 = 6_364_136_223_846_793_005;

/// PCG32, XSH RR variant (O'Neill 2014): small, fast and bit-identical on
/// every platform.
#[derive(Debug, Clone)]
pub(crate) struct Pcg32 {
    state: u64,
    increment: u64,
}

impl Pcg32 {
    /// The generator for one `stream` of `seed`. Distinct streams of one seed
    /// produce distinct sequences.
    pub(crate) fn new(seed: u64, stream: u64) -> Self {
        let mut rng = Self {
            state: 0,
            increment: (stream << 1) | 1,
        };
        rng.next_u32();
        rng.state = rng.state.wrapping_add(seed);
        rng.next_u32();
        rng
    }

    pub(crate) fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(MULTIPLIER).wrapping_add(self.increment);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        xorshifted.rotate_right((old >> 59) as u32)
    }

    /// Uniform in `[0, 1)`.
    pub(crate) fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / (1u32 << 24) as f32)
    }

    pub(crate) fn next_pair(&mut self) -> [f32; 2] {
        [self.next_f32(), self.next_f32()]
    }
}

/// Mix two values into one well-spread key (the SplitMix64 finaliser).
pub(crate) fn mix(a: u64, b: u64) -> u64 {
    let mut z = a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
