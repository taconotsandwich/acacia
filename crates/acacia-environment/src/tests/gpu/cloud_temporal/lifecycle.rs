use std::sync::Arc;

use super::*;

fn qualify(gpu: &GpuDevice) {
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let mut fixture = Fixture::new(gpu, 1.0, true);
            fixture.clouds().scattering_albedo = 0.9;
            super::super::sky_view::spawn_light(
                &mut fixture.scene.app,
                super::super::sky_view::sun(
                    acacia_light3d::AtmosphereLight::Primary,
                    Vec3::ONE,
                    10.0,
                ),
                Vec3::Y,
            );
            let weather = fixture.weather(super::super::clouds::weather(&[255; 4]));
            let view = fixture.view(1);
            let medium = Options {
                quality: CloudQuality::Medium,
                samples,
                scale,
                ..Default::default()
            };
            let high = Options {
                quality: CloudQuality::High,
                ..medium
            };
            let mut previous = fixture.frame(gpu, view, medium);
            for _ in 0..4 {
                previous = fixture.frame(gpu, view, medium);
            }
            let changed = fixture.frame(gpu, view, high);
            assert_eq!(
                changed.raw_size, previous.raw_size,
                "Medium and High keep the same actual march extent"
            );
            assert_eq!(changed.resolved_size, Some(high.size));
            assert!(
                changed.frame > 0 && changed.skipped() == 0,
                "quality change invalidates cloud history without resetting the view"
            );
            let mut skipped = 0;
            let mut stable = changed;
            for _ in 0..32 {
                stable = fixture.frame(gpu, view, high);
                skipped += stable.skipped();
            }
            assert!(
                skipped > 0,
                "positive High reuse control must run before reset oracles"
            );
            assert!(
                stable
                    .image()
                    .iter()
                    .any(|pixel| pixel.x > 0.01 && pixel.w < 0.9)
            );
            let exposed = fixture.frame(
                gpu,
                view,
                Options {
                    exposure: 4.0,
                    ..high
                },
            );
            assert_eq!(exposed.frame, stable.frame + 1);
            for (a, b) in exposed.image().iter().zip(stable.image()) {
                assert!(
                    (a.w - b.w).abs() < 0.001,
                    "exposure cannot scale transmission"
                );
                assert!(
                    (a.truncate() - b.truncate() * 4.0).abs().max_element() < 0.02,
                    "only retained radiance uses actual pre-exposure ratio"
                );
            }
            assert!(
                exposed.skipped() > 0,
                "unchanged noise pair must admit actual warm history before replacement"
            );
            let original_noise = fixture
                .scene
                .app
                .world
                .resource::<CloudNoiseState>()
                .textures
                .clone()
                .unwrap();
            super::super::clouds::noise(&mut fixture.scene.app, gpu, [255; 2]);
            let replacement_noise = fixture
                .scene
                .app
                .world
                .resource::<CloudNoiseState>()
                .textures
                .clone()
                .unwrap();
            assert!(!Arc::ptr_eq(&original_noise, &replacement_noise));
            let replaced = fixture.frame(gpu, view, high);
            assert_eq!(replaced.frame, exposed.frame + 1);
            assert_eq!(
                replaced.skipped(),
                0,
                "equal-content noise replacement on the same device invalidates cloud history"
            );
            let resumed = fixture.frame(gpu, view, high);
            assert!(Arc::ptr_eq(
                fixture
                    .scene
                    .app
                    .world
                    .resource::<CloudNoiseState>()
                    .textures
                    .as_ref()
                    .unwrap(),
                &replacement_noise
            ));
            assert!(
                resumed.skipped() > 0,
                "the same replacement pair admits successfully retained new history"
            );
            assert!(weather.reload_with(super::super::clouds::weather(&[0, 255, 255, 255])));
            let clear = fixture.frame(gpu, view, high);
            assert_eq!(clear.skipped(), 0);
            assert!(
                clear.image().iter().all(|pixel| *pixel == Vec4::W),
                "same-asset weather reload must not retain the old cloudy transport"
            );
            assert!(weather.reload_with(super::super::clouds::weather(&[255; 4])));
            let restored = fixture.frame(gpu, view, high);
            assert_eq!(restored.skipped(), 0);
            assert!(restored.image().iter().any(|pixel| pixel.w < 0.9));
            let masked = fixture.frame(
                gpu,
                view,
                Options {
                    clouds: false,
                    ..high
                },
            );
            assert!(masked.raw.is_none() && masked.resolved.is_none());
            for pixel in masked.hdr {
                assert!(
                    (pixel - Vec4::new(8.0, 12.0, 16.0, 0.375))
                        .abs()
                        .max_element()
                        < 0.004
                );
            }
            assert_eq!(
                fixture.frame(gpu, view, high).skipped(),
                0,
                "disabled output cannot revive old fields"
            );
            fixture.frame(
                gpu,
                view,
                Options {
                    publish: false,
                    ..high
                },
            );
            assert_eq!(
                fixture.frame(gpu, view, high).skipped(),
                0,
                "typed metadata alone cannot replace actual retained textures"
            );
            let capture = fixture.frame(
                gpu,
                view,
                Options {
                    capture: true,
                    ..high
                },
            );
            assert!(
                capture.resolved.is_none() && capture.skipped() == 0,
                "captures bypass view accumulation and checkerboard"
            );
            assert_eq!(fixture.frame(gpu, view, high).skipped(), 0);
            fixture.finish_frame();
            let gap = fixture.frame(gpu, view, high);
            assert_eq!(gap.frame, 0);
            assert_eq!(gap.skipped(), 0);
            let resized = fixture.frame(
                gpu,
                view,
                Options {
                    size: (20, 12),
                    ..high
                },
            );
            assert_eq!(resized.frame, 0);
            assert_eq!(resized.resolved_size, Some((20, 12)));
        }
    }

    let mut perspective_fixture = Fixture::new(gpu, 1.0, true);
    let perspective_view = View {
        perspective: true,
        ..perspective_fixture.view(1)
    };
    for _ in 0..16 {
        perspective_fixture.frame(gpu, perspective_view, Options::default());
    }
    let moved_view = View {
        position: perspective_view.position + Vec3::X * 300.0,
        direction: Vec3::new(0.4, 1.0, 0.0).normalize(),
        ..perspective_view
    };
    let moved_image = perspective_fixture.frame(gpu, moved_view, Options::default());
    let mut reference_fixture = Fixture::new(gpu, 1.0, true);
    let reference_view = View {
        camera: reference_fixture.scene.camera,
        ..moved_view
    };
    let reference_image = reference_fixture.frame(
        gpu,
        reference_view,
        Options {
            quality: CloudQuality::Reference,
            ..Default::default()
        },
    );
    let raw_edges = moved_image
        .raw
        .as_ref()
        .zip(moved_image.raw_size)
        .map(|(raw, size)| {
            let width = size.0.max(1) as usize;
            raw[0]
                .chunks(width)
                .enumerate()
                .take(4)
                .map(|(y, row)| {
                    let edge = |x: usize| {
                        let at = y * width + x;
                        (
                            raw[0].get(at).copied(),
                            raw[2].get(at).map(|v| v.x),
                            raw[3].get(at).map(|v| v.w),
                        )
                    };
                    (y, edge(0), edge(row.len().saturating_sub(1)))
                })
                .collect::<Vec<_>>()
        });
    eprintln!(
        "cloud lifecycle moved perspective frame={} current_size={:?} raw_size={:?} reference_size={:?} skipped={} raw_first4_left_right_transport_stop_radius={raw_edges:?}",
        moved_image.frame,
        moved_image.resolved_size.or(moved_image.raw_size),
        moved_image.raw_size,
        reference_image.resolved_size.or(reference_image.raw_size),
        moved_image.skipped()
    );
    same_image(moved_image.image(), reference_image.image(), 0.055);

    let mut fixture = Fixture::new(gpu, 1.0, true);
    let a = fixture.view(1);
    let a2 = View { target: 2, ..a };
    let b = View {
        camera: fixture.scene.app.world.spawn(),
        target: 3,
        position: a.position + Vec3::X * 8000.0,
        ..a
    };
    let mut baseline = Vec::new();
    for _ in 0..32 {
        baseline = vec![
            fixture.render(gpu, a, Options::default()),
            fixture.render(
                gpu,
                a2,
                Options {
                    exposure: 4.0,
                    ..Default::default()
                },
            ),
            fixture.render(gpu, b, Options::default()),
        ];
        fixture.finish_frame();
    }
    let b_first = fixture.render(gpu, b, Options::default());
    let a2_second = fixture.render(
        gpu,
        a2,
        Options {
            exposure: 4.0,
            ..Default::default()
        },
    );
    let a_last = fixture.render(gpu, a, Options::default());
    fixture.finish_frame();
    same_image(b_first.image(), baseline[2].image(), 0.001);
    same_image(a2_second.image(), baseline[1].image(), 0.001);
    same_image(a_last.image(), baseline[0].image(), 0.001);
    fixture.history.cut_camera(a.camera);
    let b_uncut = fixture.render(gpu, b, Options::default());
    let a_cut = fixture.render(gpu, a, Options::default());
    let a2_cut = fixture.render(
        gpu,
        a2,
        Options {
            exposure: 4.0,
            ..Default::default()
        },
    );
    fixture.finish_frame();
    assert_eq!(b_uncut.frame, b_first.frame + 1);
    assert_eq!((a_cut.frame, a2_cut.frame), (0, 0));
    assert_eq!((a_cut.skipped(), a2_cut.skipped()), (0, 0));
    same_image(a_cut.image(), baseline[0].image(), 0.001);
    let moved = fixture.frame(
        gpu,
        View {
            position: a.position + Vec3::X * 50.0,
            ..a
        },
        Options::default(),
    );
    assert_eq!(
        moved.frame, 1,
        "ordinary camera movement resumes the same view after Cut"
    );
    same_image(moved.image(), baseline[0].image(), 0.001);
}

#[test]
fn native_cloud_history_is_per_output_and_rejects_changed_or_missing_inputs() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        qualify(&gpu);
    }
}
#[test]
fn portable_cloud_history_is_per_output_and_rejects_changed_or_missing_inputs() {
    if let Some(gpu) = super::super::portable_gpu() {
        qualify(&gpu);
    }
}
