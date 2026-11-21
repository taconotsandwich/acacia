use acacia_material::DIFFUSION_PROFILE_ENERGY;

use super::oracle::reference::{DIVISIONS, Kernel, compact_source, radius};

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
    let coarse = Kernel::new(1.0, 1.0, DIVISIONS[0]);
    let fine = Kernel::new(1.0, 1.0, DIVISIONS[1]);
    let source = compact_source();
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
        "independent finite reference: radial/angular=1024/2048, deposited_positions=5242880, reusable_bins={}/{}, active_sources={active}, source_pixels=14400, reference_L1_change={change}",
        coarse.taps.len(),
        fine.taps.len(),
    );

    // GPU24's actual planar footprint, retained exactly as its f32 value.
    let texel = f64::from(f32::from_bits(0x3d4c_cc80));
    let mut failed = Vec::new();
    for (channel, distance) in super::DISTANCES.into_iter().enumerate() {
        let distance = f64::from(distance);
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
                "GPU24 independent reference c{channel}: d_m={distance}, texel_m={texel}, divisions={divisions}, bins={}, mass={mass}, moment_m2={moment}",
                kernel.taps.len(),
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
            "selected independent reference c{channel}: pair={DIVISIONS:?}, moment_relative={relative}, normalized_spatial_L1={spatial}",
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
