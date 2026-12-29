use acacia_gpu::GpuDevice;
use glam::{DVec3, Vec2, Vec3};

use super::area_reference::Emitter;
use super::case::{Case, Light, State};
use super::{Frame, Probe, RawProbe, reference, render};

fn point(frame: &Frame, x: usize, y: usize, at: usize) -> DVec3 {
    DVec3::new(
        frame.value(x, y, at),
        frame.value(x, y, at + 1),
        frame.value(x, y, at + 2),
    )
}

pub(super) fn qualify(gpu: &GpuDevice) {
    let shaders = super::super::super::physical::library(gpu);
    let probe = Probe::new(gpu);
    let raw = RawProbe::new(gpu);
    for light in [Light::Rect, Light::Disc] {
        for offset in [0.0, -0.1] {
            let mut base = Case {
                label: "finite-emitter-backside-boundary",
                light,
                horizon: Some(offset),
                thickness: 0.0,
                ..Default::default()
            };
            acacia_material::engine::set_diffusion_profile_scatter_distance(&mut base.profile, 1e-6);
            acacia_material::engine::set_diffusion_profile_scatter_color(&mut base.profile, Vec3::ONE);
            acacia_material::engine::set_diffusion_profile_thickness_range(&mut base.profile, Vec2::ZERO);
            acacia_material::engine::set_diffusion_profile_ior(&mut base.profile, 1.0);
            acacia_material::engine::set_diffusion_profile_transmission_tint(&mut base.profile, Vec3::ZERO);
            let unity_off = render(gpu, &shaders, &probe, &raw, State::Back, base);
            let mut unity_profile = base.profile;
            acacia_material::engine::set_diffusion_profile_transmission_tint(&mut unity_profile, Vec3::ONE);
            let unity = render(
                gpu,
                &shaders,
                &probe,
                &raw,
                State::Back,
                Case {
                    profile: unity_profile,
                    ..base
                },
            );
            acacia_material::engine::set_diffusion_profile_ior(&mut base.profile, 1.4);
            let off = render(gpu, &shaders, &probe, &raw, State::Back, base);
            let mut back_profile = base.profile;
            acacia_material::engine::set_diffusion_profile_transmission_tint(&mut back_profile, Vec3::ONE);
            let back = render(
                gpu,
                &shaders,
                &probe,
                &raw,
                State::Back,
                Case {
                    profile: back_profile,
                    ..base
                },
            );
            let emitter = Emitter::from_case(base);
            let mut observed = [0.0; 3];
            let mut expected = [0.0; 3];
            let mut budget = [0.0; 3];
            let mut reference_change: f64 = 0.0;
            let mut min_support = u32::MAX;
            for y in 12..20 {
                for x in 12..20 {
                    for r in (4..16).chain(20..34) {
                        for frame in [&unity, &off, &back] {
                            assert_eq!(
                                frame.record(x, y, r),
                                unity_off.record(x, y, r),
                                "Tint/IOR controls retain actual geometry, irradiance, camera and profile header"
                            );
                        }
                    }
                    let p = point(&back, x, y, 22);
                    let normal = point(&back, x, y, 12).normalize();
                    let (coarse, _) = emitter.mean(p, -normal, f64::from(base.profile.ior()), 512);
                    let (mean, support) = emitter.mean(p, -normal, f64::from(base.profile.ior()), 1024);
                    assert!(support > 100, "actual contributing finite back hemisphere");
                    assert!(
                        mean > 0.0 && (mean - coarse).abs() < 1e-4,
                        "independent per-pixel reference convergence is required"
                    );
                    reference_change = reference_change.max((mean - coarse).abs());
                    min_support = min_support.min(support);
                    let exit = reference::interface(
                        normal.dot((-p).normalize()).clamp(0.0, 1.0),
                        f64::from(base.profile.ior()),
                    );
                    for c in 0..3 {
                        let incident = unity.value(x, y, 16 + c) - unity_off.value(x, y, 16 + c);
                        let measured = back.value(x, y, 16 + c) - off.value(x, y, 16 + c);
                        assert!(
                            incident > 0.0,
                            "independent IOR1/Tint control has positive LTC backside flux"
                        );
                        let predicted = incident * mean * exit;
                        // The numerical boundary approximation is budgeted separately
                        // from reference convergence and captured storage/arithmetic.
                        let numerical = incident * exit * (2e-4 + (mean - coarse).abs());
                        let unit = 0.5 * f64::from(f32::EPSILON);
                        let gamma = 104.0 * unit / (1.0 - 104.0 * unit);
                        let uncertainty = back.bound(x, y, c)
                            + off.bound(x, y, c)
                            + (unity.bound(x, y, c) + unity_off.bound(x, y, c)) * mean * exit
                            + numerical
                            + 4.0 * gamma * predicted.abs();
                        assert!(
                            (measured - predicted).abs() <= uncertainty,
                            "{light:?} offset{offset} pixel{x},{y} c{c}:measured{measured},expected{predicted},budget{uncertainty}"
                        );
                        observed[c] += measured;
                        expected[c] += predicted;
                        budget[c] += uncertainty;
                    }
                }
            }
            eprintln!(
                "thin finite {light:?} offset{offset}:4frames,64 witnesses,min_support{min_support},reference_change{reference_change},RGB{observed:?},expected{expected:?},budget{budget:?}"
            );
            for c in 0..3 {
                assert!(expected[c] > 20.0 * budget[c], "resolvable finite-source thin control");
                assert!(
                    observed[c] > 4.0 * budget[c],
                    "positive horizon/asymmetric-cap thin term"
                );
            }
        }
    }
}
