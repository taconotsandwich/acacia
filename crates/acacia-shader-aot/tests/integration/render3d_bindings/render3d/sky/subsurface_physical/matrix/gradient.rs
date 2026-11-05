use std::collections::BTreeSet;

use acacia_gpu::GpuDevice;
use acacia_material::ShadingModel;

use super::super::probe::Probe;
use super::super::{Frame, storage_interval};
use super::scene::{self, SIZE, Scene};

#[derive(Clone, Copy, Debug)]
enum Mode {
    Mask,
    Eye,
    Metal,
}

fn ramp(x: u32, y: u32, n: u32) -> u8 {
    let position = |v: u32| (2.0 * (v as f64 + 0.5) / n as f64 - 1.0).abs();
    let radial = position(x).max(position(y));
    (255.0 * ((radial - 0.25) / 0.625).clamp(0.0, 1.0)).round() as u8
}

fn check(frame: &Frame, mode: Mode) -> (usize, usize, usize) {
    let n = frame.size as usize;
    let mut zero = 0;
    let mut full = 0;
    let mut diffuse = 0;
    let mut levels = BTreeSet::new();
    let mut minimum = f64::INFINITY;
    let mut maximum: f64 = 0.0;
    for y in 0..n {
        for x in 0..n {
            assert!(frame.value(x, y, 20) < 1.0, "actual gradient geometry");
            let model = frame.record(x, y, 21);
            assert!(model[0] >> 4 != 0, "actual ready profile");
            assert_eq!(
                model[0] & 15,
                if matches!(mode, Mode::Eye) {
                    ShadingModel::Eye as u8
                } else {
                    ShadingModel::Standard as u8
                }
            );
            let byte = ramp(x as u32, y as u32, n as u32);
            let expected = match mode {
                Mode::Mask => f64::from(byte) / 255.0,
                Mode::Eye => {
                    assert_eq!(model[3], byte, "iris data retains its own byte");
                    1.0 - f64::from(byte) / 255.0
                }
                Mode::Metal => {
                    if byte == 255 {
                        0.0
                    } else {
                        1.0
                    }
                }
            };
            let alpha = frame.value(x, y, 7);
            let [lo, hi] = storage_interval(expected, 8.0 * f64::from(f32::EPSILON) * expected);
            assert!(
                (lo..=hi).contains(&alpha),
                "{mode:?} x{x}y{y}: mask {alpha}, expected {expected}, interval[{lo},{hi}]"
            );
            levels.insert(alpha.to_bits());
            if expected == 0.0 {
                zero += 1;
                for c in 0..4 {
                    assert_eq!(
                        frame.record(x, y, 16 + c),
                        frame.record(x, y, c),
                        "alpha0 must preserve sharp exactly at{x},{y},c{c}"
                    );
                }
            } else {
                for c in 0..3 {
                    let incident = frame.value(x, y, 4 + c) / alpha;
                    assert!(
                        incident.is_finite() && incident > 0.01,
                        "lit eligible gradient"
                    );
                    minimum = minimum.min(incident);
                    maximum = maximum.max(incident);
                    diffuse += usize::from(!frame.preserves(x, y, c));
                }
            }
            full += usize::from(expected == 1.0);
        }
    }
    assert!(
        zero >= n && full >= n,
        "measured zero/full endpoints ({zero}/{full})"
    );
    assert!(
        maximum - minimum > 0.02,
        "actual normal-induced incident contrast"
    );
    if !matches!(mode, Mode::Metal) {
        assert!(levels.len() >= n / 4, "rendered smooth mask levels");
    }
    assert!(
        diffuse >= n,
        "eligible gradient must actually diffuse beyond storage/arithmetic"
    );
    eprintln!(
        "SSS {mode:?} gradient n{n}: zero={zero},full={full},levels={},diffused_components={diffuse},incident_range={minimum}..{maximum}",
        levels.len()
    );
    (zero, full, diffuse)
}

pub(super) fn qualify(gpu: &GpuDevice) {
    let probe = Probe::new(gpu);
    let mut rows = 0;
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            for mode in [Mode::Mask, Mode::Eye, Mode::Metal] {
                let n = (SIZE as f32 * scale) as u32;
                let mut material = scene::material();
                material.normal_texture = Some(scene::normal(n));
                match mode {
                    Mode::Mask => {
                        material.transmission_texture = Some(scene::texture(
                            n,
                            (0..n * n)
                                .flat_map(|i| [0, 128, ramp(i % n, i / n, n), 255])
                                .collect(),
                        ))
                    }
                    Mode::Eye => {
                        material.shading_model = ShadingModel::Eye;
                        material.clearcoat_texture = Some(scene::texture(
                            n,
                            (0..n * n)
                                .flat_map(|i| [ramp(i % n, i / n, n), 128, 0, 255])
                                .collect(),
                        ));
                    }
                    Mode::Metal => {
                        material.metallic = 1.0;
                        material.metallic_roughness_texture = Some(scene::texture(
                            n,
                            (0..n * n)
                                .flat_map(|i| {
                                    [
                                        0,
                                        255,
                                        if ramp(i % n, i / n, n) == 255 { 255 } else { 0 },
                                        255,
                                    ]
                                })
                                .collect(),
                        ));
                    }
                }
                let mut scene = Scene::new(gpu, samples, scale, SIZE, SIZE, material);
                scene.set_sss(false);
                let baseline = scene.render(gpu);
                let off = scene.trace.take();
                assert_eq!(off.len(), 1);
                assert!(!off[0].split && off[0].source == "hdr");
                scene.set_sss(true);
                let capture = probe.install(&mut scene.app, gpu, n);
                let active = scene.render(gpu);
                let observations = scene.trace.take();
                assert_eq!(observations.len(), 1);
                assert!(
                    observations[0].split
                        && observations[0].source == "sss_hdr"
                        && !observations[0].jitter
                );
                let first = Frame::new(capture.read(&scene.app, gpu), n);
                check(&first, mode);
                let witness = if matches!(mode, Mode::Mask) {
                    15 * SIZE as usize + 15
                } else {
                    0
                };
                assert!(
                    baseline[witness][..3].iter().any(|&v| v > 5),
                    "lit ordinary endpoint control"
                );
                assert_eq!(
                    active[witness], baseline[witness],
                    "ordinary endpoint remains exact after split/gather"
                );
                let repeated = scene.render(gpu);
                scene::exact(&repeated, &active, "static non-TAA gradient");
                let second = Frame::new(capture.read(&scene.app, gpu), n);
                for y in 0..n as usize {
                    for x in 0..n as usize {
                        for record in [4, 5, 6, 7, 16, 17, 18, 19, 21] {
                            assert_eq!(
                                first.record(x, y, record),
                                second.record(x, y, record),
                                "stable raw non-TAA gradient at{x},{y},record{record}"
                            );
                        }
                    }
                }
                rows += 1;
                eprintln!(
                    "SSS gradient completed row{rows}: {mode:?},samples{samples},scale{scale},real_frames3"
                );
            }
        }
    }
    assert_eq!(rows, 12);
    eprintln!("SSS gradient completed12 rows/36 actual frames");
}
