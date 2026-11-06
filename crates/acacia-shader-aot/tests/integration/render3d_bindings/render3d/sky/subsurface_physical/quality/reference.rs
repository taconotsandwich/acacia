use std::collections::BTreeMap;

use acacia_material::DIFFUSION_PROFILE_ENERGY;

pub(super) const DIVISIONS: [usize; 2] = [1024, 2048];

pub(super) struct Kernel {
    taps: Vec<(i32, i32, f64)>,
}

pub(super) fn radius(distance: f64) -> f64 {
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
    pub(super) fn new(distance: f64, texel: f64, divisions: usize) -> Self {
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

    pub(super) fn apply(&self, input: &[f64], size: usize) -> Vec<f64> {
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

#[test]
fn independent_annular_reference_retains_physical_mass_and_moment() {
    let distance = 1.0;
    let texel = 0.25;
    let kernel = Kernel::new(distance, texel, 512);
    let first = kernel.taps.iter().fold([0.0; 2], |mut sum, &(x, y, w)| {
        sum[0] += f64::from(x) * texel * w;
        sum[1] += f64::from(y) * texel * w;
        sum
    });
    assert!(first.iter().all(|x| x.abs() < 1e-12));
    let r = radius(distance);
    let integral = |scale: f64| {
        let x = r / scale;
        scale.powi(3) * (2.0 - (-x).exp() * (x * x + 2.0 * x + 2.0))
    };
    let analytic = (integral(distance) + integral(3.0 * distance))
        / (4.0 * distance * f64::from(DIFFUSION_PROFILE_ENERGY));
    let sampled: f64 = kernel
        .taps
        .iter()
        .map(|&(x, y, w)| f64::from(x * x + y * y) * texel * texel * w)
        .sum();
    assert!(
        (sampled / analytic - 1.0).abs() < 0.005,
        "dense independent reference moment sampled={sampled}, analytic={analytic}"
    );
    let mut impulse = vec![0.0; 161 * 161];
    impulse[80 * 161 + 80] = 7.0;
    let output = kernel.apply(&impulse, 161);
    assert!((output.iter().sum::<f64>() - 7.0).abs() < 1e-10);
    let started = std::time::Instant::now();
    let coarse = Kernel::new(1.0, 1.0, DIVISIONS[0]);
    let fine = Kernel::new(1.0, 1.0, DIVISIONS[1]);
    let source: Vec<f64> = (0..120 * 120)
        .map(|i| {
            let x = (i % 120) as f64 + 0.5 - 60.0;
            let y = (i / 120) as f64 + 0.5 - 60.0;
            (1.0 - (x * x + y * y) / 300.0).max(0.0).powi(2)
        })
        .collect();
    let active = source.iter().filter(|&&v| v > 0.0).count();
    let a = coarse.apply(&source, 120);
    let b = fine.apply(&source, 120);
    let incident: f64 = source.iter().sum();
    let change = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum::<f64>() / incident;
    assert!(
        change <= 0.0005,
        "bounded reference convergence for a compact smooth source: {change}"
    );
    assert!((b.iter().sum::<f64>() / incident - 1.0).abs() < 1e-11);
    println!(
        "independent finite reference: radial/angular=1024/2048, deposited_positions=5242880, reusable_bins={}/{}, active_sources={active}, source_pixels=14400, reference_L1_change={change}, cpu_elapsed_ms={}, vector_storage_bytes={}",
        coarse.taps.len(),
        fine.taps.len(),
        started.elapsed().as_millis(),
        (source.len() + a.len() + b.len()) * std::mem::size_of::<f64>()
    );

    // GPU24's actual planar footprint, retained exactly as its f32 value.
    let texel = f64::from(f32::from_bits(0x3d4c_cc80));
    let mut failed = Vec::new();
    for (channel, distance) in super::DISTANCES.into_iter().enumerate() {
        let distance = f64::from(distance);
        let started = std::time::Instant::now();
        let mut moments = Vec::new();
        let mut outputs = Vec::new();
        for divisions in [256, 512, 1024, 2048] {
            let kernel = Kernel::new(distance, texel, divisions);
            let mass: f64 = kernel.taps.iter().map(|&(_, _, w)| w).sum();
            let moment = kernel
                .taps
                .iter()
                .map(|&(x, y, w)| f64::from(x * x + y * y) * texel * texel * w)
                .sum::<f64>()
                / mass;
            assert!(mass.is_finite() && (mass - 1.0).abs() < 1e-11);
            assert!(moment.is_finite() && moment > distance * distance);
            println!(
                "GPU24 independent reference c{channel}: d_m={distance}, texel_m={texel}, divisions={divisions}, bins={}, mass={mass}, moment_m2={moment}, elapsed_ms={}",
                kernel.taps.len(),
                started.elapsed().as_millis()
            );
            moments.push(moment);
            if DIVISIONS.contains(&divisions) {
                outputs.push(kernel.apply(&source, 120));
            }
        }
        for (index, pair) in moments.windows(2).enumerate() {
            let relative = (pair[1] - pair[0]).abs() / pair[1];
            println!(
                "GPU24 independent moment c{channel}: coarse={},fine={}, relative={relative}",
                256usize << index,
                512usize << index
            );
        }
        let [coarse, fine] = DIVISIONS.map(|divisions| {
            let index = [256, 512, 1024, 2048]
                .iter()
                .position(|&n| n == divisions)
                .unwrap();
            moments[index]
        });
        let relative = (fine - coarse).abs() / fine;
        assert_eq!(outputs.len(), 2);
        let spatial = outputs[0]
            .iter()
            .zip(&outputs[1])
            .map(|(a, b)| (a - b).abs())
            .sum::<f64>()
            / incident;
        assert!(
            spatial <= 0.0005,
            "selected reference spatial convergence c{channel}:{spatial}"
        );
        for output in &outputs {
            assert!((output.iter().sum::<f64>() / incident - 1.0).abs() < 1e-10);
        }
        println!(
            "selected independent reference c{channel}: pair={DIVISIONS:?}, moment_relative={relative}, normalized_spatial_L1={spatial}, total_ms={}",
            started.elapsed().as_millis()
        );
        if relative > 0.0005 {
            failed.push((channel, relative));
        }
    }
    assert!(
        failed.is_empty(),
        "actual RGB footprint requires reference refinement: {failed:?}"
    );
}
