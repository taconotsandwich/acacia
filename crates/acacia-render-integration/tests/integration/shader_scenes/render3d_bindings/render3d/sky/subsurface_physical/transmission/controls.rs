use acacia_core::engine::ToGlam;
use acacia_gpu::GpuDevice;
use glam::{DVec3, Vec2, Vec3};

use super::super::half_neighbors;
use super::area_reference::Emitter;
use super::case::{Case, Light, State};
use super::{Probe, RawProbe, reference, render};

fn vector(frame: &super::Frame, x: usize, y: usize, at: usize) -> DVec3 {
    DVec3::new(
        frame.value(x, y, at),
        frame.value(x, y, at + 1),
        frame.value(x, y, at + 2),
    )
}

fn compare(front: &super::Frame, off: &super::Frame, back: &super::Frame, case: Case) {
    let mut observed = [0.0; 3];
    let mut expected = [0.0; 3];
    let mut budget = [0.0; 3];
    let d = acacia_material::engine::diffusion_profile_channel_distances(&case.profile)
        .to_array()
        .map(f64::from);
    let tint = case.profile.transmission_tint().to_array().map(f64::from);
    let normalized = case.controls()[1];
    let thickness = f64::from(case.profile.thickness_range().x)
        + f64::from(case.profile.thickness_range().y - case.profile.thickness_range().x) * normalized;
    for y in 12..20 {
        for x in 12..20 {
            for r in (8..16).chain(20..34) {
                assert_eq!(front.record(x, y, r), off.record(x, y, r), "front/off geometry/camera");
                assert_eq!(back.record(x, y, r), off.record(x, y, r), "back/off geometry/camera");
            }
            let point = vector(back, x, y, 22);
            let normal = vector(back, x, y, 12).normalize();
            let view = (-point).normalize();
            let exit = normal.dot(view).clamp(0.0, 1.0);
            let incident = case.incident(point, State::Back);
            let entry = (-normal.dot(incident)).clamp(0.0, 1.0);
            assert!(entry > 0.5 && exit > 0.9, "conditioned interface directions");
            let mut through = reference::throughput(d, thickness, tint, f64::from(case.profile.ior()), entry, exit);
            let mut boundary_relative = 0.0;
            if matches!(case.light, Light::Rect | Light::Disc) {
                let emitter = Emitter::from_case(case);
                let (coarse, _) = emitter.mean(point, -normal, f64::from(case.profile.ior()), 128);
                let (mean, positive) = emitter.mean(point, -normal, f64::from(case.profile.ior()), 256);
                assert!(positive > 1000 && mean > 0.9 && (mean - coarse).abs() < 1e-4);
                let centre = reference::interface(entry, f64::from(case.profile.ior()));
                for value in &mut through {
                    *value *= mean / centre;
                }
                boundary_relative = (2e-4 + (mean - coarse).abs()) / mean;
            }
            let cosine = if matches!(case.light, Light::Rect | Light::Disc) {
                exit
            } else {
                let half = (view + case.incident(point, State::Front)).normalize();
                half.dot(view).clamp(0.0, 1.0)
            };
            let f0 = front.value(x, y, 11).powi(2);
            let kd = 1.0 - (f0 + (1.0 - f0) * (1.0 - cosine).powi(5));
            assert!(kd > 0.9, "well-conditioned ordinary front-light calibration");
            for c in 0..3 {
                let measured = back.value(x, y, 16 + c) - off.value(x, y, 16 + c);
                let incident = front.value(x, y, 4 + c) - off.value(x, y, 4 + c);
                assert!(incident > 0.0, "positive front incident light for each light kind");
                // The captured front E/PI already contains mask and exposure once,
                // before albedo. Mirror placement preserves incident attenuation and
                // finite-emitter form factor; remove only the ordinary Fresnel kd.
                let scale = through[c] * back.value(x, y, 8 + c) / kd;
                let predicted = incident * scale;
                let spacing = |f: &super::Frame| {
                    let value = f.value(x, y, 4 + c);
                    let [previous, next] = half_neighbors(value);
                    (value - previous).max(next - value)
                };
                let unit = 0.5 * f64::from(f32::EPSILON);
                let gamma = 104.0 * unit / (1.0 - 104.0 * unit);
                let error = back.bound(x, y, c)
                    + off.bound(x, y, c)
                    + (spacing(front) + spacing(off)) * scale
                    + (4.0 * gamma + boundary_relative) * predicted.abs();
                assert_eq!(
                    back.record(x, y, 4 + c),
                    off.record(x, y, 4 + c),
                    "thin light is sharp; never spatially diffused a second time"
                );
                assert!(
                    (measured - predicted).abs() <= error,
                    "{} pixel{x},{y} channel{c}: measured{measured},expected{predicted},budget{error}",
                    case.label
                );
                observed[c] += measured;
                expected[c] += predicted;
                budget[c] += error;
            }
        }
    }
    for c in 0..3 {
        if expected[c] > 0.0 {
            assert!(expected[c] > 100.0 * budget[c], "positive well-resolved channel");
        } else {
            assert!(observed[c].abs() <= budget[c]);
        }
    }
    eprintln!(
        "thin {} {:?}:frames3,64 independent calibrated witnesses; RGB{observed:?},expected{expected:?},budget{budget:?}",
        case.label, case.light
    );
}

pub(super) fn profiles(gpu: &GpuDevice) {
    let shaders = super::super::super::physical::library(gpu);
    let probe = Probe::new(gpu);
    let raw = RawProbe::new(gpu);
    let base = Case::default();
    assert_eq!(base.packed(), [0xa0, 0x8b], "original red control");
    let mut zero = base;
    zero.label = "zero-thickness-distance-tint-ior-endpoints";
    acacia_material::engine::set_diffusion_profile_scatter_color(&mut zero.profile, Vec3::new(1.0, 0.4, 0.0));
    acacia_material::engine::set_diffusion_profile_thickness_range(&mut zero.profile, Vec2::ZERO);
    acacia_material::engine::set_diffusion_profile_transmission_tint(&mut zero.profile, Vec3::new(0.8, 0.0, 0.25));
    acacia_material::engine::set_diffusion_profile_ior(&mut zero.profile, 1.0);
    zero.thickness = 0.0;
    for case in [
        base,
        Case {
            label: "mask-once",
            mask: 0.5,
            ..base
        },
        Case {
            label: "albedo-once",
            base: [0.25, 0.5, 0.75, 1.0],
            ..base
        },
        Case {
            label: "exposure-once",
            ev100: 12.0,
            ..base
        },
        zero,
    ] {
        let front = render(gpu, &shaders, &probe, &raw, State::Front, case);
        let off = render(gpu, &shaders, &probe, &raw, State::Off, case);
        let back = render(gpu, &shaders, &probe, &raw, State::Back, case);
        compare(&front, &off, &back, case);
    }
}

pub(super) fn lights(gpu: &GpuDevice) {
    let shaders = super::super::super::physical::library(gpu);
    let probe = Probe::new(gpu);
    let raw = RawProbe::new(gpu);
    for light in [Light::Point, Light::Spot, Light::Rect, Light::Disc] {
        let mut case = Case {
            label: "shared-light",
            light,
            ..Default::default()
        };
        if light == Light::Point {
            case.thickness = 1.0;
            let mut scatter = case.profile.scatter_color();
            scatter.z = 0.0;
            acacia_material::engine::set_diffusion_profile_scatter_color(&mut case.profile, scatter.to_glam());
            acacia_material::engine::set_diffusion_profile_ior(&mut case.profile, 1.7);
        }
        if light == Light::Spot {
            case.volume = Some([0, 128, 64, 255]);
        }
        let front = render(gpu, &shaders, &probe, &raw, State::Front, case);
        let off = render(gpu, &shaders, &probe, &raw, State::Off, case);
        let back = render(gpu, &shaders, &probe, &raw, State::Back, case);
        compare(&front, &off, &back, case);
        let control = if matches!(light, Light::Rect | Light::Disc) {
            State::WrongSide
        } else {
            State::Range
        };
        let dark = render(gpu, &shaders, &probe, &raw, control, case);
        for y in 12..20 {
            for x in 12..20 {
                for c in 0..3 {
                    assert_eq!(
                        dark.record(x, y, 16 + c),
                        off.record(x, y, 16 + c),
                        "{light:?} actual range/sidedness control"
                    );
                }
            }
        }
        eprintln!("thin {light:?}:actual {control:?} fourth-frame control passed");
    }
}
