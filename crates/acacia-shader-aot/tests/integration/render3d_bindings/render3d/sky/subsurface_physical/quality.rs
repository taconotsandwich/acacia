mod reference;
mod scene;

use acacia_gpu::GpuDevice;

use super::Frame;
use super::probe::Probe;
#[allow(
    dead_code,
    reason = "benchmark entrypoints also use prepared oracle fixtures"
)]
#[path = "../../../../../../benches/support/subsurface_quality.rs"]
mod oracle;
use oracle::reference::DISTANCES;
use oracle::{Signals, check};

const SIZE: u32 = 120;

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

fn signals(off: &Frame, on: &Frame, channel: usize, scale: f64, texel: f64) -> Signals {
    let n = SIZE as usize;
    let radius = oracle::reference::radius(f64::from(DISTANCES[channel]));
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
                if !check(&signal, channel, texel, color.is_some(), |message| {
                    eprintln!("{message}")
                })
                .accepted
                {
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
