use super::*;

fn support(gpu: &GpuDevice) {
    let mut fixture = Fixture::new(gpu, 1.0, true);
    fixture.clouds().extinction = 0.0001;
    let view = View {
        position: Vec3::new(2500.0, 1500.0, 0.0),
        direction: Vec3::X,
        span: 2.0,
        ..fixture.view(1)
    };
    let reference = fixture.frame(
        gpu,
        view,
        Options {
            quality: CloudQuality::Reference,
            size: (1, 1),
            ..Default::default()
        },
    );
    let raw = reference.raw.unwrap();
    let step = 100_000.0 / 64.0;
    let count = (0.001_f64.ln() / (-0.0001 * f64::from(step))).ceil();
    let end = count as f32 * step;
    let centroid = 10_000.0 - end / (f32::exp(end * 0.0001) - 1.0);
    let position = Vec3::new(raw[2][0].y, raw[2][0].z, raw[2][0].w);
    let radius = raw[3][0].w;
    assert!(
        (position.x - view.position.x - centroid).abs() < step * 0.5,
        "extinction centroid must agree with a homogeneous absorbing column"
    );
    assert!(
        position.x - radius <= view.position.x && position.x + radius >= view.position.x + end,
        "support must include finite segment endpoints, including the last contributing early-exit segment"
    );
    assert!(
        position.x + radius < view.position.x + 100_000.0 - step,
        "unprocessed tail cannot be treated as contributing support"
    );
    assert!((raw[0][0].w - (-0.0001 * end).exp()).abs() < 1.0e-5);
    let clear = fixture.frame(
        gpu,
        View {
            position: Vec3::ZERO,
            ..view
        },
        Options {
            quality: CloudQuality::Reference,
            size: (1, 1),
            ..Default::default()
        },
    );
    assert_eq!(clear.raw.as_ref().unwrap()[0][0], Vec4::W);
    assert_eq!(
        clear.raw.as_ref().unwrap()[3][0].w,
        -2.0,
        "computed clear has its own sentinel"
    );

    fixture.clouds().extinction = 0.0003;
    let view = fixture.view(2);
    let bootstrap = fixture.frame(
        gpu,
        view,
        Options {
            samples: 4,
            ..Default::default()
        },
    );
    assert_eq!(
        bootstrap.skipped(),
        0,
        "a new view must compute every raw cell"
    );
    let mut skipped = 0;
    for _ in 0..32 {
        skipped += fixture
            .frame(
                gpu,
                view,
                Options {
                    samples: 4,
                    ..Default::default()
                },
            )
            .skipped();
    }
    assert!(
        skipped > 0,
        "High must actually reuse admissible history instead of always marching"
    );
    let stopped = fixture.frame(
        gpu,
        view,
        Options {
            samples: 4,
            depths: [super::super::cloud_depth::device_depth(900.0); 2],
            ..Default::default()
        },
    );
    assert_eq!(
        stopped.skipped(),
        0,
        "new foreground visibility must force the existing march"
    );
    assert!(
        stopped.image().iter().all(|pixel| *pixel == Vec4::W),
        "no retained cloud segment behind the new foreground may survive"
    );
    assert!(
        stopped.resolved.as_ref().unwrap()[1]
            .iter()
            .any(|pixel| pixel.w < 0.9),
        "background column remains independent for uncovered samples"
    );
    for pixel in stopped.hdr {
        assert!(
            (pixel - Vec4::new(8.0, 12.0, 16.0, 0.375))
                .abs()
                .max_element()
                < 0.004
        );
    }
    let partially_stopped = Options {
        samples: 4,
        depths: [
            super::super::cloud_depth::device_depth(2000.0),
            super::super::cloud_depth::device_depth(20_000.0),
        ],
        split: 0.5,
        ..Default::default()
    };
    for _ in 0..8 {
        fixture.frame(gpu, view, partially_stopped);
    }
    let revealed = fixture.frame(
        gpu,
        view,
        Options {
            depths: [super::super::cloud_depth::device_depth(20_000.0); 2],
            ..partially_stopped
        },
    );
    same_image(
        revealed.image(),
        &revealed.resolved.as_ref().unwrap()[1],
        0.001,
    );
    let raw_size = revealed.raw_size.unwrap();
    assert!(
        (0..raw_size.1)
            .all(|row| revealed.raw.as_ref().unwrap()[3][(row * raw_size.0) as usize].w != -1.0),
        "revealed foreground must march instead of inheriting a partially stopped old column"
    );
    let odd = fixture.frame(
        gpu,
        View { target: 3, ..view },
        Options {
            size: (3, 3),
            ..Default::default()
        },
    );
    assert_eq!(odd.raw_size, Some((1, 1)));
    let history = fixture
        .scene
        .app
        .world
        .resource::<acacia_render::CurrentViewHistory>();
    assert_eq!(
        history
            .state()
            .get::<acacia_render::RenderConvergence>()
            .unwrap()
            .remaining_frames(),
        144,
        "actual allocated 1x1 RAW at native3x3 needs72 phases, not rounded-viewport18"
    );

    let mut advancing = Fixture::new(gpu, 1.0, true);
    let below = advancing.view(1);
    let mut last_warm = advancing.frame(gpu, below, Options::default());
    for _ in 1..32 {
        last_warm = advancing.frame(gpu, below, Options::default());
    }
    assert!(
        last_warm.skipped() > 0,
        "warm positive must actually reuse cloud history before the origin advances"
    );
    let inside = View {
        position: Vec3::new(below.position.x, 2000.0, below.position.z),
        ..below
    };
    let after_advance = advancing.frame(gpu, inside, Options::default());
    assert!(
        after_advance.frame > 0,
        "ordinary camera movement must keep the view continuity control"
    );
    assert_eq!(
        after_advance.skipped(),
        0,
        "support crossing the new ray origin must use the current march"
    );
    let mut fresh = Fixture::new(gpu, 1.0, true);
    let reference_view = View {
        camera: fresh.scene.camera,
        ..inside
    };
    let current_reference = fresh.frame(
        gpu,
        reference_view,
        Options {
            quality: CloudQuality::Reference,
            ..Default::default()
        },
    );
    same_image(after_advance.image(), current_reference.image(), 0.001);

    let mut compensated = Fixture::new(gpu, 1.0, true);
    compensated.clouds().bottom_altitude = 4.0;
    compensated.clouds().thickness = 8.0;
    compensated.clouds().extinction = 0.05;
    let first_view = View {
        position: Vec3::ZERO,
        near: 16.0,
        far: 1040.0,
        ..compensated.view(1)
    };
    let mut warm = compensated.frame(gpu, first_view, Options::default());
    for _ in 1..32 {
        warm = compensated.frame(gpu, first_view, Options::default());
    }
    assert!(
        warm.skipped() > 0,
        "same-ray positive must actually reuse history"
    );
    let previous_vp = compensated
        .scene
        .app
        .world
        .resource::<CurrentRenderView>()
        .view_projection;
    let shifted = View {
        position: Vec3::Y * 8.0,
        near: 8.0,
        far: 1032.0,
        ..first_view
    };
    let changed = compensated.frame(gpu, shifted, Options::default());
    assert_eq!(
        compensated
            .scene
            .app
            .world
            .resource::<CurrentRenderView>()
            .view_projection,
        previous_vp,
        "compensated orthographic change must preserve exact VP"
    );
    assert_eq!(
        changed.skipped(),
        0,
        "same VP cannot hide a changed actual ray origin"
    );
    let mut fresh = Fixture::new(gpu, 1.0, true);
    fresh.clouds().bottom_altitude = 4.0;
    fresh.clouds().thickness = 8.0;
    fresh.clouds().extinction = 0.05;
    let reference = fresh.frame(
        gpu,
        View {
            camera: fresh.scene.camera,
            ..shifted
        },
        Options {
            quality: CloudQuality::Reference,
            ..Default::default()
        },
    );
    same_image(changed.image(), reference.image(), 0.001);
}

fn patterned(gpu: &GpuDevice) -> (Fixture, View) {
    let mut fixture = Fixture::new(gpu, 1.0, true);
    super::super::clouds::noise(&mut fixture.scene.app, gpu, [128; 2]);
    fixture.clouds().scattering_albedo = 0.9;
    fixture.clouds().wind = glam::Vec2::new(1000.0, 0.0);
    super::super::sky_view::spawn_light(
        &mut fixture.scene.app,
        super::super::sky_view::sun(acacia_light3d::AtmosphereLight::Primary, Vec3::ONE, 10.0),
        Vec3::Y,
    );
    let data = (0..31u32)
        .flat_map(|index| {
            let red = if (1..=3).contains(&index) {
                255
            } else if (index * 13 + index * index) % 11 < 5 {
                0
            } else {
                255
            };
            [red, 255, 255, 255]
        })
        .collect();
    fixture.weather(acacia_image::Texture {
        width: 31,
        height: 1,
        format: acacia_image::ImageFormat::Rgba8,
        data,
        mips: Vec::new(),
    });
    let view = View {
        position: Vec3::new(21_000.0, 0.0, 0.0),
        span: 80_000.0,
        ..fixture.view(1)
    };
    (fixture, view)
}

fn error(actual: &[Vec4], reference: &[Vec4]) -> (f32, f32) {
    let peak = reference
        .iter()
        .map(|pixel| pixel.truncate().max_element())
        .fold(0.0, f32::max)
        .max(0.001);
    let radiance = actual
        .iter()
        .zip(reference)
        .map(|(a, b)| (a.truncate() - b.truncate()).abs().dot(Vec3::ONE) / (3.0 * peak))
        .sum::<f32>()
        / actual.len() as f32;
    let transmission = actual
        .iter()
        .zip(reference)
        .map(|(a, b)| (a.w - b.w).abs())
        .sum::<f32>()
        / actual.len() as f32;
    (radiance, transmission)
}

fn area_reference(fixture: &mut Fixture, gpu: &GpuDevice, view: View, scale: u32) -> Vec<Vec4> {
    let native = Options::default().size;
    let size = (native.0 * scale, native.1 * scale);
    let rendered = fixture.frame(
        gpu,
        view,
        Options {
            quality: CloudQuality::Reference,
            size,
            ..Default::default()
        },
    );
    let mut integrated = Vec::with_capacity((native.0 * native.1) as usize);
    for y in 0..native.1 {
        for x in 0..native.0 {
            let mut transport = Vec4::ZERO;
            for sy in 0..scale {
                for sx in 0..scale {
                    let at = (y * scale + sy) * size.0 + x * scale + sx;
                    transport += rendered.image()[at as usize];
                }
            }
            integrated.push(transport / (scale * scale) as f32);
        }
    }
    integrated
}

fn clear_gaps(reference: &[Vec4]) -> (f32, Vec<usize>) {
    let peak = reference
        .iter()
        .map(|pixel| pixel.truncate().max_element())
        .fold(0.0, f32::max);
    let gaps = reference
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel.w > 0.999 && pixel.truncate().max_element() < peak * 0.01)
        .map(|(index, _)| index)
        .collect();
    (peak, gaps)
}

fn keeps_gaps(actual: &[Vec4], reference: &[Vec4]) -> bool {
    let (peak, gaps) = clear_gaps(reference);
    gaps.iter().all(|index| {
        actual[*index].w > 0.98 && actual[*index].truncate().max_element() < peak * 0.08
    })
}

fn keeps_detail(actual: &[Vec4], reference: &[Vec4]) -> bool {
    let (width, height) = Options::default().size;
    [10, 12].into_iter().all(|x| {
        let column = |pixels: &[Vec4]| {
            (0..height)
                .map(|y| pixels[(y * width + x) as usize])
                .sum::<Vec4>()
                / height as f32
        };
        let expected = column(reference);
        let observed = column(actual);
        let radiance = expected.truncate().max_element();
        let opacity = 1.0 - expected.w;
        radiance > 0.01
            && opacity > 0.05
            && observed.truncate().max_element() >= radiance * 0.6
            && observed.truncate().max_element() <= radiance * 1.4
            && 1.0 - observed.w >= opacity * 0.6
            && 1.0 - observed.w <= opacity * 1.4
    })
}

fn contrast(stage: &str, snapshot: &Snapshot, reference: &[Vec4]) {
    let actual = snapshot.image();
    let width = snapshot.resolved_size.or(snapshot.raw_size).unwrap().0;
    let (peak, gaps) = clear_gaps(reference);
    let actual_peak = actual
        .iter()
        .map(|pixel| pixel.truncate().max_element())
        .fold(0.0, f32::max);
    assert!(
        peak > 0.01 && actual_peak >= peak * 0.6 && actual_peak <= peak * 1.4,
        "{stage}: convergence must preserve a positive radiance peak"
    );
    assert!(
        !gaps.is_empty() && reference.iter().any(|pixel| pixel.w < 0.85),
        "{stage}: Reference must contain real clear gaps and cloud contrast"
    );
    assert!(
        keeps_gaps(actual, reference),
        "{stage}: blurred cloud radiance cannot fill Reference gaps; reference_peak={peak}, radiance_limit={}, transmission_limit=0.98, error={:?}, gap_xy_actual_reference={:?}",
        peak * 0.08,
        error(actual, reference),
        gaps.iter()
            .map(|index| (
                *index % width as usize,
                *index / width as usize,
                actual[*index],
                reference[*index]
            ))
            .collect::<Vec<_>>()
    );
    let expected_coverage = reference.iter().filter(|pixel| pixel.w < 0.95).count();
    let actual_coverage = actual.iter().filter(|pixel| pixel.w < 0.95).count();
    assert!(
        actual_coverage.abs_diff(expected_coverage) <= 8,
        "{stage}: cloud edge coverage may move by at most one pixel per row"
    );
    assert!(
        keeps_detail(actual, reference),
        "{stage}: isolated cloud radiance and opacity must retain their local Reference detail"
    );
}

fn convergence(gpu: &GpuDevice) {
    let (mut reference_fixture, view) = patterned(gpu);
    let reference8 = area_reference(&mut reference_fixture, gpu, view, 8);
    let reference = area_reference(&mut reference_fixture, gpu, view, 16);
    let refinement = error(&reference8, &reference);
    assert!(
        refinement.0 < 0.01 && refinement.1 < 0.001,
        "independent Reference spatial refinement must stabilize both quantities: {refinement:?}"
    );
    let (width, height) = Options::default().size;
    for y in 0..height {
        assert_eq!(
            reference[(y * width + 1) as usize],
            Vec4::W,
            "the authored fully clear footprint is exactly transparent"
        );
        assert!(
            reference[(y * width + 5) as usize].w < 0.85,
            "the broad plateau must be a real opaque Reference control"
        );
    }
    assert!(keeps_detail(&reference, &reference));
    let blurred: Vec<_> = reference
        .iter()
        .enumerate()
        .map(|(index, pixel)| {
            let x = index as u32 % width;
            let row = index - x as usize;
            *pixel * 0.5
                + reference[row + x.saturating_sub(1) as usize] * 0.25
                + reference[row + (x + 1).min(width - 1) as usize] * 0.25
        })
        .collect();
    assert!(
        !keeps_gaps(&blurred, &reference),
        "the gap oracle must reject spatial blur"
    );
    assert!(
        !keeps_detail(&blurred, &reference),
        "the detail oracle must reject spatial blur"
    );
    let (mut accumulated, view) = patterned(gpu);
    let (mut current_only, current_view) = patterned(gpu);
    let (mut fixed_phase, fixed_view) = patterned(gpu);
    let options = Options {
        quality: CloudQuality::Medium,
        ..Default::default()
    };
    let first = accumulated.frame(gpu, view, options);
    let first_error = error(first.image(), &reference);
    assert!(
        first_error.0 > 0.01 && first_error.1 > 0.01,
        "fixture must expose reduced-resolution error in both L and T"
    );
    let mut last = first;
    let mut one_cycle = (0.0, 0.0);
    let mut off_error = (0.0, 0.0);
    let mut phase_changes = 0;
    let mut previous_raw: Option<Vec<Vec4>> = None;
    let mut fixed_raw: Option<Vec<Vec4>> = None;
    for index in 1..=64 {
        last = accumulated.frame(gpu, view, options);
        assert_eq!(
            last.skipped(),
            0,
            "Medium control computes the same private phases without checkerboard"
        );
        let off = current_only.frame(
            gpu,
            current_view,
            Options {
                publish: false,
                ..options
            },
        );
        if index > 32 {
            let value = error(off.image(), &reference);
            off_error.0 += value.0 / 32.0;
            off_error.1 += value.1 / 32.0;
        }
        if let Some(previous) = &previous_raw {
            phase_changes += usize::from(*previous != off.raw.as_ref().unwrap()[0]);
        }
        previous_raw = Some(off.raw.as_ref().unwrap()[0].clone());
        fixed_phase.history.cut_camera(fixed_view.camera);
        let fixed = fixed_phase.frame(
            gpu,
            fixed_view,
            Options {
                publish: false,
                ..options
            },
        );
        if let Some(previous) = &fixed_raw {
            assert_eq!(
                *previous,
                fixed.raw.as_ref().unwrap()[0],
                "fixed-phase negative control must remain fixed"
            );
        }
        fixed_raw = Some(fixed.raw.as_ref().unwrap()[0].clone());
        if index == 32 {
            one_cycle = error(last.image(), &reference);
        }
    }
    let final_error = error(last.image(), &reference);
    let demanded_improvement = (off_error.0 * 0.2, off_error.1 * 0.2);
    eprintln!(
        "cloud convergence Reference refinement={refinement:?} history_off={off_error:?} demanded20percent={demanded_improvement:?} accumulated={final_error:?}"
    );
    assert!(
        refinement.0 < demanded_improvement.0 * 0.25
            && refinement.1 < demanded_improvement.1 * 0.25,
        "Reference refinement uncertainty must be small beside the demanded gain"
    );
    assert!(
        phase_changes >= 48,
        "history-off control must march genuinely changing phases"
    );
    assert!(
        one_cycle.0 < first_error.0
            && one_cycle.1 < first_error.1
            && final_error.0 < first_error.0 * 0.9
            && final_error.1 < first_error.1 * 0.9,
        "both transport quantities must converge across full phase cycles: first={first_error:?}, cycle={one_cycle:?}, final={final_error:?}"
    );
    assert!(
        final_error.0 < off_error.0 * 0.8 && final_error.1 < off_error.1 * 0.8,
        "accumulation must beat identical-phase history-off control: accumulated={final_error:?}, off={off_error:?}"
    );
    contrast("Medium accumulation", &last, &reference);
    accumulated
        .scene
        .app
        .world
        .resource_mut::<Time>()
        .advance_seconds_before_schedule(5.0);
    reference_fixture
        .scene
        .app
        .world
        .resource_mut::<Time>()
        .advance_seconds_before_schedule(5.0);
    let advected = accumulated.frame(gpu, view, options);
    let reference_view = View {
        camera: reference_fixture.scene.camera,
        ..view
    };
    let reference_advected = area_reference(&mut reference_fixture, gpu, reference_view, 16);
    let advected_error = error(advected.image(), &reference_advected);
    assert!(
        advected_error.0 < 0.1 && advected_error.1 < 0.1,
        "wind must reproject cloud transport by the actual unwrapped displacement: {advected_error:?}"
    );
    let moved_view = View {
        position: view.position + Vec3::X * 5000.0,
        ..view
    };
    let moved = accumulated.frame(gpu, moved_view, options);
    let reference_view = View {
        camera: reference_fixture.scene.camera,
        ..moved_view
    };
    let reference_moved = area_reference(&mut reference_fixture, gpu, reference_view, 16);
    let moved_error = error(moved.image(), &reference_moved);
    assert!(
        moved_error.0 < 0.1 && moved_error.1 < 0.1,
        "camera reprojection must follow the cloud column rather than the opaque endpoint: {moved_error:?}"
    );
    let (mut checkerboard, checker_view) = patterned(gpu);
    let mut checker_image = checkerboard.frame(gpu, checker_view, Options::default());
    for _ in 0..64 {
        checker_image = checkerboard.frame(gpu, checker_view, Options::default());
    }
    let checker_error = error(checker_image.image(), &reference);
    assert!(checker_error.0 < first_error.0 * 0.9 && checker_error.1 < first_error.1 * 0.9);
    contrast("High checkerboard", &checker_image, &reference);
}

#[test]
fn native_cloud_support_and_checkerboard_preserve_finite_visibility() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        support(&gpu);
    }
}
#[test]
fn portable_cloud_support_and_checkerboard_preserve_finite_visibility() {
    if let Some(gpu) = super::super::portable_gpu() {
        support(&gpu);
    }
}
#[test]
fn native_cloud_history_converges_without_blurring_reference_gaps() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        convergence(&gpu);
    }
}
#[test]
fn portable_cloud_history_converges_without_blurring_reference_gaps() {
    if let Some(gpu) = super::super::portable_gpu() {
        convergence(&gpu);
    }
}
