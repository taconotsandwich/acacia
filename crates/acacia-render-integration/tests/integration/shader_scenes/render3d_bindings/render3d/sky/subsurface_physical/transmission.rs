//! Focused thin transmission through the shared scene, linear and raw probes.
use acacia_core::engine::ToGlam;
mod area_reference;
mod case;
mod contacts;
mod controls;
mod horizon;
mod outputs;
mod reference;

use super::super::subsurface_mixed::probe::{Probe as RawProbe, RECORDS as RAW_RECORDS};
use super::Frame;
use super::probe::{Probe, SIZE};
use acacia_core::MaterialPipelineKind;
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;
use acacia_material::DiffusionProfileTable;
use acacia_shader::ShaderLibrary;
use case::{Case, State};
use std::sync::Arc;

fn render(
    gpu: &GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    probe: &Arc<Probe>,
    raw: &Arc<RawProbe>,
    state: State,
    case: Case,
) -> Frame {
    super::super::surface::SurfaceScene {
        samples: 4,
        scale: 1.0,
        forward: false,
        transmission: 0.0,
        kind: MaterialPipelineKind::Pbr,
        altitude: 0.0,
        role: AtmosphereLight::None,
        base_color: case.base,
    }
    .render_readback(
        gpu,
        shaders,
        false,
        |app| {
            case::setup(app, state, case);
            (probe.install(app, gpu, SIZE), raw.install(app, gpu))
        },
        |app, pixels, (capture, raw_capture)| {
            assert_eq!(pixels.len(), (SIZE * SIZE * 4) as usize);
            let frame = Frame::new(capture.read(app, gpu), SIZE);
            let packed = case.packed();
            let (records, source) = raw_capture.read(app, gpu);
            assert_eq!(source, "sss_hdr");
            assert_eq!(records.len(), (SIZE * SIZE * RAW_RECORDS * 4) as usize);
            let record = |x: usize, y: usize, lane: usize| -> [u8; 4] {
                let at = ((y * SIZE as usize + x) * RAW_RECORDS as usize + lane) * 4;
                records[at..at + 4].try_into().unwrap()
            };
            for y in 12..20 {
                for x in 12..20 {
                    frame.covered(x, y);
                    let [low, high] = super::storage_interval(case.controls()[0], 0.0);
                    assert!(
                        (low..=high).contains(&frame.value(x, y, 7)),
                        "decoded mask stored with full coverage"
                    );
                    assert_eq!(frame.value(x, y, 19), 1.0, "published surface executed");
                    assert!(frame.value(x, y, 14) < -0.99, "front face points toward camera");
                    for sample in 0..4 {
                        assert_eq!(record(x, y, sample), frame.record(x, y, 21));
                        assert_eq!(
                            record(x, y, 4 + sample),
                            [packed[0], packed[1], 1, 0],
                            "actual authored/decoded payload and covered raw sample"
                        );
                        assert_eq!(record(x, y, 8 + sample), frame.record(x, y, 20));
                    }
                    assert_eq!(record(x, y, 12), frame.record(x, y, 21));
                    assert_eq!(
                        record(x, y, 13),
                        [packed[0], packed[1], 0, 0],
                        "resolved packed controls"
                    );
                }
            }
            let table = app.world.resource::<DiffusionProfileTable>().gpu_profiles();
            let profile = &table[usize::from(frame.header(16, 16) >> 4)];
            assert_eq!(
                &profile.scatter[..3],
                &acacia_material::engine::diffusion_profile_channel_distances(&case.profile).to_array()
            );
            assert_eq!(
                profile.transmission,
                case.profile
                    .transmission_tint()
                    .to_glam()
                    .extend(case.profile.ior())
                    .to_array()
            );
            assert_eq!(
                profile.thickness,
                [
                    case.profile.thickness_range().x,
                    case.profile.thickness_range().y,
                    0.0,
                    0.0
                ]
            );
            eprintln!(
                "thin {} {state:?}:64 covered witnesses,256 raw controls,64 resolved controls; centre={:?}",
                case.label,
                std::array::from_fn::<_, 3, _>(|c| frame.value(16, 16, 16 + c))
            );
            frame
        },
    )
}

pub fn backside(gpu: &GpuDevice) {
    let shaders = super::super::physical::library(gpu);
    let probe = Probe::new(gpu);
    let raw = RawProbe::new(gpu);
    let case = Case::default();
    assert_eq!(case.packed(), [0xa0, 0x8b]);
    let front = render(gpu, &shaders, &probe, &raw, State::Front, case);
    let off = render(gpu, &shaders, &probe, &raw, State::Off, case);
    let back = render(gpu, &shaders, &probe, &raw, State::Back, case);
    let thickness = f64::from(0.01_f32) + f64::from(0.02_f32 - 0.01_f32) * 32.0 / 127.0;
    let throughput = reference::throughput([0.05, 0.02, 0.0075], thickness, [0.8, 0.5, 0.25], 1.4, 1.0, 1.0);
    let mut positive = [0.0; 3];
    let mut observed = [0.0; 3];
    let mut budget = [0.0; 3];
    let mut predicted = [0.0; 3];
    for y in 12..20 {
        for x in 12..20 {
            for r in (8..16).chain(20..34) {
                assert_eq!(
                    front.record(x, y, r),
                    off.record(x, y, r),
                    "front/off geometry, profile and camera"
                );
                assert_eq!(
                    back.record(x, y, r),
                    off.record(x, y, r),
                    "back/off geometry, profile and camera"
                );
            }
            for c in 0..3 {
                positive[c] += front.value(x, y, 16 + c) - off.value(x, y, 16 + c);
                observed[c] += back.value(x, y, 16 + c) - off.value(x, y, 16 + c);
                budget[c] += back.bound(x, y, c) + off.bound(x, y, c);
                predicted[c] +=
                    throughput[c] * 10_000.0 / std::f64::consts::PI * back.value(x, y, 8 + c) * back.value(x, y, 31);
            }
        }
    }
    eprintln!(
        "thin native4x frames3 witnesses64: front_delta={positive:?},back_delta={observed:?},storage_arithmetic={budget:?},normal_incidence_model={predicted:?}"
    );
    for c in 0..3 {
        assert!(
            positive[c] > 1.0,
            "positive front-lit geometry/lighting control channel{c}: {positive:?}"
        );
        assert!(
            predicted[c] > 100.0 * budget[c],
            "resolved controls predict measurable thin signal"
        );
    }
    assert!(
        (0..3).all(|c| observed[c] > 4.0 * budget[c]),
        "missing per-light backside transmission: {observed:?}; uncertainty={budget:?}; expected positive={predicted:?}"
    );
}

pub fn profiles(gpu: &GpuDevice) {
    controls::profiles(gpu);
}
pub fn lights(gpu: &GpuDevice) {
    controls::lights(gpu);
    horizon::qualify(gpu);
}
pub fn ordinary_forward(gpu: &GpuDevice) {
    outputs::ordinary_and_forward(gpu);
}
pub fn shadows(gpu: &GpuDevice) {
    outputs::shadows(gpu);
}
pub fn contacts(gpu: &GpuDevice) {
    contacts::qualify(gpu);
}
