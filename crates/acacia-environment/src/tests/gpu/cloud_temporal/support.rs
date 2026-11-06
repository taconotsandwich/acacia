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
