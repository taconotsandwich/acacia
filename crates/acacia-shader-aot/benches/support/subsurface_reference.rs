use std::collections::BTreeMap;

use acacia_material::DIFFUSION_PROFILE_ENERGY;

pub const DIVISIONS: [usize; 2] = [1024, 2048];

pub struct Kernel {
    pub taps: Vec<(i32, i32, f64)>,
}

pub fn radius(distance: f64) -> f64 {
    let fraction = f64::from(DIFFUSION_PROFILE_ENERGY);
    let mut lo: f64 = 0.0;
    let mut hi: f64 = 64.0;
    for _ in 0..80 {
        let x = (lo + hi) * 0.5;
        if 1.0 - 0.25 * (-x).exp() - 0.75 * (-x / 3.0).exp() < fraction {
            lo = x;
        } else {
            hi = x;
        }
    }
    (lo + hi) * 0.5 * distance
}

impl Kernel {
    // Independent uniform annuli with exact analytic CDF mass and uniform
    // angles. Neither the production Gauss nodes nor its phase table enters.
    pub fn new(distance: f64, texel: f64, divisions: usize) -> Self {
        assert!(distance > 0.0 && texel > 0.0 && divisions >= 64);
        let radius = radius(distance);
        let fraction = f64::from(DIFFUSION_PROFILE_ENERGY);
        let mut bins = BTreeMap::new();
        for ring in 0..divisions {
            let lo = radius * ring as f64 / divisions as f64;
            let hi = radius * (ring + 1) as f64 / divisions as f64;
            let delta = (hi - lo) / distance;
            let mass = ((-lo / distance).exp() * -(-delta).exp_m1()
                + 3.0 * (-lo / (3.0 * distance)).exp() * -(-delta / 3.0).exp_m1())
                / (4.0 * fraction * divisions as f64);
            let midpoint = (lo + hi) / (2.0 * texel);
            for angle in 0..divisions {
                let theta = std::f64::consts::TAU * (angle as f64 + 0.5) / divisions as f64;
                let offset = (
                    (midpoint * theta.cos()).round() as i32,
                    (midpoint * theta.sin()).round() as i32,
                );
                *bins.entry(offset).or_insert(0.0) += mass;
            }
        }
        let mass: f64 = bins.values().sum();
        assert!(
            (mass - 1.0).abs() <= 1e-11,
            "independent truncated kernel mass {mass}"
        );
        Self {
            taps: bins.into_iter().map(|((x, y), w)| (x, y, w)).collect(),
        }
    }

    pub fn apply(&self, input: &[f64], size: usize) -> Vec<f64> {
        assert_eq!(input.len(), size * size);
        let mut output = vec![0.0; input.len()];
        for (index, &value) in input.iter().enumerate() {
            if value == 0.0 {
                continue;
            }
            assert!(value.is_finite() && value > 0.0);
            let x = (index % size) as i32;
            let y = (index / size) as i32;
            for &(dx, dy, weight) in &self.taps {
                let target_x = x + dx;
                let target_y = y + dy;
                if (0..size as i32).contains(&target_x) && (0..size as i32).contains(&target_y) {
                    output[target_y as usize * size + target_x as usize] += value * weight;
                }
            }
        }
        output
    }
}

pub const SIZE: usize = 120;
pub const DISTANCES: [f32; 3] = [0.05, 0.05 * 0.4, 0.05 * 0.15];
pub const TEXEL: f64 = f32::from_bits(0x3d4c_cc80) as f64;

pub fn compact_source() -> Vec<f64> {
    (0..120 * 120)
        .map(|i| {
            let x = (i % 120) as f64 + 0.5 - 60.0;
            let y = (i / 120) as f64 + 0.5 - 60.0;
            (1.0 - (x * x + y * y) / 300.0).max(0.0).powi(2)
        })
        .collect()
}

pub fn footprint_reference(source: &[f64], channel: usize) -> Vec<Vec<f64>> {
    let distance = f64::from(DISTANCES[channel]);
    let mut outputs = Vec::new();
    for divisions in [256, 512, 1024, 2048] {
        let kernel = Kernel::new(distance, TEXEL, divisions);
        let mass: f64 = kernel.taps.iter().map(|&(_, _, weight)| weight).sum();
        let moment = kernel
            .taps
            .iter()
            .map(|&(x, y, weight)| f64::from(x * x + y * y) * TEXEL * TEXEL * weight)
            .sum::<f64>()
            / mass;
        assert!(mass.is_finite() && (mass - 1.0).abs() < 1e-11);
        assert!(moment.is_finite() && moment > distance * distance);
        if DIVISIONS.contains(&divisions) {
            outputs.push(kernel.apply(source, SIZE));
        }
    }
    outputs
}
