mod reference;
mod scene;

use std::time::Instant;

use acacia_gpu::GpuDevice;

use super::Frame;
use super::probe::Probe;
use reference::Kernel;

const SIZE: u32 = 120;
const DISTANCES: [f32; 3] = [0.05, 0.05 * 0.4, 0.05 * 0.15];

fn geometry(off: &Frame, on: &Frame, scale: f64) -> f64 {
    let n = SIZE as usize;
    let signed_h = on.value(1, 0, 22) - on.value(0, 0, 22);
    let signed_v = on.value(0, 1, 23) - on.value(0, 0, 23);
    let h = signed_h.abs();
    assert!(
        (h / scale - 1.0).abs() < 1e-4,
        "captured physical texel width"
    );
    assert!(
        (signed_v.abs() / h - 1.0).abs() < 1e-4,
        "square projected tangent footprint"
    );
    let tolerance = 128.0 * f64::from(f32::EPSILON) * 60.0 * scale;
    let header = on.header(0, 0);
    let depth = on.record(0, 0, 20);
    for y in 0..n {
        for x in 0..n {
            off.covered(x, y);
            on.covered(x, y);
            assert_eq!(on.header(x, y), header);
            assert_eq!(off.header(x, y), header);
            assert_eq!(on.record(x, y, 20), depth, "uniform planar depth");
            assert_eq!(off.record(x, y, 20), depth);
            for record in 8..16 {
                assert_eq!(
                    on.record(x, y, record),
                    on.record(0, 0, record),
                    "uniform albedo/normal across padded domain"
                );
                assert_eq!(off.record(x, y, record), on.record(x, y, record));
            }
            for c in 0..3 {
                assert_eq!(on.value(x, y, 8 + c), 1.0, "one destination albedo");
                assert_eq!(off.value(x, y, 4 + c), 0.0, "zero incident light control");
                assert_eq!(off.value(x, y, c), 0.0, "zero sharp light control");
                assert_eq!(off.value(x, y, 16 + c), 0.0, "zero output light control");
            }
            assert_eq!(on.value(x, y, 7), 1.0, "mask1 and full sample coverage");
            assert_eq!(off.value(x, y, 7), 1.0);
            let world_x = on.value(x, y, 22);
            let world_y = on.value(x, y, 23);
            assert!((world_x - (x as f64 + 0.5 - n as f64 / 2.0) * signed_h).abs() <= tolerance);
            assert!((world_y - (y as f64 + 0.5 - n as f64 / 2.0) * signed_v).abs() <= tolerance);
            assert!((on.value(x, y, 24) - 60.0 * scale).abs() <= tolerance);
            for record in 22..34 {
                assert_eq!(off.record(x, y, record), on.record(x, y, record));
            }
        }
    }
    h
}

struct Signals {
    input: Vec<f64>,
    output: Vec<f64>,
    error: Vec<f64>,
    arithmetic: Vec<f64>,
    radius2: Vec<f64>,
}

fn signals(off: &Frame, on: &Frame, channel: usize, scale: f64, texel: f64) -> Signals {
    let n = SIZE as usize;
    let radius = reference::radius(f64::from(DISTANCES[channel]));
    let support = 300.0_f64.sqrt() * scale;
    let source_limit = support + texel * std::f64::consts::FRAC_1_SQRT_2;
    let output_limit = source_limit + radius + texel * std::f64::consts::FRAC_1_SQRT_2;
    let mut result = Signals {
        input: Vec::with_capacity(n * n),
        output: Vec::with_capacity(n * n),
        error: Vec::with_capacity(n * n),
        arithmetic: Vec::with_capacity(n * n),
        radius2: Vec::with_capacity(n * n),
    };
    let mut input_band = 0;
    let mut output_band = 0;
    for y in 0..n {
        for x in 0..n {
            let point = [on.value(x, y, 22), on.value(x, y, 23)];
            let r2 = point[0] * point[0] + point[1] * point[1];
            let incident = on.value(x, y, 4 + channel) - off.value(x, y, 4 + channel);
            let outgoing = on.diffuse(x, y, channel) - off.diffuse(x, y, channel);
            let margin = 60.0 * scale - point[0].abs().max(point[1].abs()) - 0.5 * texel;
            if margin <= 2.0 * (radius + texel) {
                assert_eq!(
                    incident, 0.0,
                    "measured zero excess flux in two-support input band"
                );
                input_band += 1;
            }
            if margin <= radius + texel {
                assert_eq!(
                    outgoing, 0.0,
                    "measured zero excess flux in one-support output band"
                );
                output_band += 1;
            }
            if r2.sqrt() > source_limit {
                assert_eq!(incident, 0.0, "finite point-light range");
            }
            let error = if r2.sqrt() > output_limit {
                assert_eq!(outgoing, 0.0, "finite source plus physical kernel support");
                0.0
            } else {
                on.bound(x, y, channel) + off.bound(x, y, channel)
            };
            result.input.push(incident);
            result.output.push(outgoing);
            result.error.push(error);
            result.arithmetic.push(if r2.sqrt() > output_limit {
                0.0
            } else {
                on.arithmetic(x, y, channel) + off.arithmetic(x, y, channel)
            });
            result.radius2.push(r2);
        }
    }
    assert!(
        input_band >= n && output_band >= n,
        "actual padded boundary witnesses"
    );
    let peak = result.input.iter().copied().fold(0.0, f64::max);
    assert!(
        peak > 1.0 && peak < 1000.0,
        "well-exposed positive finite source {peak}"
    );
    let row = n / 2;
    let half_width = (n / 2..n)
        .find(|&x| result.input[row * n + x] < peak * 0.5)
        .unwrap();
    let hwhm = on.value(half_width, row, 22).abs() / scale;
    assert!(
        (5.0..8.0).contains(&hwhm),
        "measured finite-field bandwidth hwhm/d_scene={hwhm}"
    );
    eprintln!(
        "SSS finite input c{channel}: peak={peak}, hwhm/d_scene={hwhm}, input_zero_band={input_band}, output_zero_band={output_band}, R_m={radius}, texel_m={texel}"
    );
    result
}

fn check(signals: Signals, channel: usize, texel: f64, require_moment: bool) -> bool {
    let started = Instant::now();
    let d = f64::from(DISTANCES[channel]);
    let coarse =
        Kernel::new(d, texel, reference::DIVISIONS[0]).apply(&signals.input, SIZE as usize);
    let reference =
        Kernel::new(d, texel, reference::DIVISIONS[1]).apply(&signals.input, SIZE as usize);
    let incident: f64 = signals.input.iter().sum();
    let reference_mass: f64 = reference.iter().sum();
    assert!(incident.is_finite() && incident > 0.0);
    let refinement: f64 = coarse
        .iter()
        .zip(&reference)
        .map(|(a, b)| (a - b).abs())
        .sum();
    assert!(
        refinement / incident <= 0.0005,
        "independent reference needs refinement: spatialL1/incident={}",
        refinement / incident
    );
    assert!(
        (reference_mass - incident).abs() / incident < 1e-10,
        "padded reference cannot lose mass at the boundary"
    );
    let outgoing: f64 = signals.output.iter().sum();
    let reduction = 16.0
        * f64::EPSILON
        * signals.input.len() as f64
        * (incident + outgoing.abs() + reference_mass);
    let energy_bound = signals.error.iter().sum::<f64>() + reduction;
    assert!(
        energy_bound / incident <= 0.005,
        "energy oracle must be conditioned, error/incident={}",
        energy_bound / incident
    );
    let residual = (outgoing - incident).abs();
    let spatial: f64 = signals
        .output
        .iter()
        .zip(&reference)
        .map(|(a, b)| (a - b).abs())
        .sum();
    let input_second: f64 = signals
        .input
        .iter()
        .zip(&signals.radius2)
        .map(|(v, r)| v * r)
        .sum::<f64>()
        / incident;
    let ref_second = reference
        .iter()
        .zip(&signals.radius2)
        .map(|(v, r)| v * r)
        .sum::<f64>()
        / reference_mass;
    let observed_second = signals
        .output
        .iter()
        .zip(&signals.radius2)
        .map(|(v, r)| v * r)
        .sum::<f64>()
        / outgoing;
    let expected_added = ref_second - input_second;
    let observed_added = observed_second - input_second;
    assert!(
        expected_added > d * d,
        "positive resolved per-channel added second moment"
    );
    let moment_refinement = coarse
        .iter()
        .zip(&signals.radius2)
        .map(|(v, r)| v * r)
        .sum::<f64>()
        / incident;
    assert!(
        (ref_second - moment_refinement).abs() / expected_added <= 0.0005,
        "independent added moment needs refinement"
    );
    let weighted_error: f64 = signals
        .error
        .iter()
        .zip(&signals.radius2)
        .map(|(e, r)| e * r)
        .sum();
    assert!(outgoing > energy_bound);
    let moment_error = (weighted_error
        + observed_second.abs() * energy_bound
        + reduction * signals.radius2.iter().copied().fold(0.0, f64::max))
        / (outgoing - energy_bound);
    let spatial_ratio = (spatial + energy_bound + refinement) / incident;
    let moment_ratio = ((observed_added - expected_added).abs()
        + moment_error
        + (ref_second - moment_refinement).abs())
        / expected_added;
    // Diagnostic decomposition only: the original verdict below is unchanged.
    let arithmetic_sum: f64 = signals.arithmetic.iter().sum();
    let arithmetic_weighted: f64 = signals
        .arithmetic
        .iter()
        .zip(&signals.radius2)
        .map(|(e, r)| e * r)
        .sum();
    let storage_sum = signals.error.iter().sum::<f64>() - arithmetic_sum;
    let storage_weighted = weighted_error - arithmetic_weighted;
    let max_radius2 = signals.radius2.iter().copied().fold(0.0, f64::max);
    let denominator = outgoing - energy_bound;
    let storage_moment_error =
        (storage_weighted + observed_second.abs() * storage_sum) / denominator;
    let arithmetic_moment_error =
        (arithmetic_weighted + observed_second.abs() * arithmetic_sum) / denominator;
    let reduction_moment_error = reduction * (max_radius2 + observed_second.abs()) / denominator;
    let reference_moment_error = (ref_second - moment_refinement).abs();
    let centered_weighted: f64 = signals
        .error
        .iter()
        .zip(&signals.radius2)
        .map(|(e, r)| e * (r - observed_second).abs())
        .sum();
    let centered_moment_error = centered_weighted / denominator + reduction_moment_error;
    let centered_ratio =
        ((observed_added - expected_added).abs() + centered_moment_error + reference_moment_error)
            / expected_added;
    eprintln!(
        "SSS moment diagnostic c{channel}: input_M2={input_second}, observed_M2={observed_second}, reference_M2={ref_second}, FP16_energy_error={storage_sum}, F32_energy_error={arithmetic_sum}, f64_reduction={reduction}, FP16_weighted_error={storage_weighted}, F32_weighted_error={arithmetic_weighted}, FP16_normalized_moment_error={}, F32_normalized_moment_error={}, f64_normalized_moment_error={}, reference_normalized_moment_error={}, raw_normalized_M2_error={}, current_ratio={moment_ratio}, provisional_centered_weighted_error={centered_weighted}, provisional_centered_ratio={centered_ratio}",
        storage_moment_error / expected_added,
        arithmetic_moment_error / expected_added,
        reduction_moment_error / expected_added,
        reference_moment_error / expected_added,
        (observed_added - expected_added).abs() / expected_added
    );
    let good = residual <= energy_bound
        && spatial_ratio <= 0.02
        && (!require_moment || moment_ratio <= 0.05);
    eprintln!(
        "SSS finite c{channel}: incident={incident}, outgoing={outgoing}, energy_residual={residual}, energy_bound={energy_bound}, reference_L1={refinement}, normalized_spatial_L1_with_error={spatial_ratio}, added_moment_m2={observed_added}, reference_added_m2={expected_added}, normalized_moment_error_with_bound={moment_ratio}, moment_enforced={require_moment}, oracle_cpu_ms={}, signal_storage_bytes={}, accepted={good}",
        started.elapsed().as_millis(),
        (signals.input.len() * 5 + reference.len() + coarse.len()) * std::mem::size_of::<f64>()
    );
    good
}

pub fn qualify(gpu: &GpuDevice) {
    let probe = Probe::new(gpu);
    let mut failures = Vec::new();
    let mut rows = 0;
    for samples in [1, 4] {
        for color in [None, Some(0), Some(1), Some(2)] {
            let mut scene = scene::Scene::new(gpu, &probe, samples, color);
            let off = scene.render(gpu, false);
            let on = scene.render(gpu, true);
            let scale = f64::from(scene.scale);
            let texel = geometry(&off, &on, scale);
            let channels: Vec<_> = color.map_or_else(|| vec![0, 1, 2], |c| vec![c]);
            eprintln!(
                "SSS finite reached2 real{samples}x frames, color={color:?}, source={}x{}, diagnostic={}x{}",
                SIZE,
                SIZE,
                SIZE * 34,
                SIZE
            );
            for channel in channels {
                let signal = signals(&off, &on, channel, scale, texel);
                if !check(signal, channel, texel, color.is_some()) {
                    failures.push((samples, color, channel));
                }
            }
            rows += 1;
        }
    }
    eprintln!(
        "SSS finite completed rows={rows}, real_frames={}, failed_controls={failures:?}",
        rows * 2
    );
    assert!(
        failures.is_empty(),
        "finite-field diffusion violates physical energy/spatial/moment budgets"
    );
}
