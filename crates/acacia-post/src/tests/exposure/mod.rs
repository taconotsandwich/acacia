use super::*;
use acacia_gpu::{TextureFormat, TextureHandle};
use acacia_render::CameraSourceKind;
use acacia_render::debug::compiled_pass_names;
use acacia_render::settings::RenderPipelineSettings;
use acacia_render3d::ExposureSettings;

#[test]
fn bins_split_sixteen_stops_either_side_of_one_evenly() {
    for nothing in [0.0, -1.0, f32::NAN, (-17.0f32).exp2()] {
        assert_eq!(luminance_bin(nothing), 0, "{nothing}");
    }
    assert_eq!(luminance_bin((-16.0f32).exp2()), 1);
    assert_eq!(luminance_bin(1.0), 128);
    assert_eq!(luminance_bin((16.0f32).exp2()), 255);
    assert_eq!(luminance_bin(f32::INFINITY), 255);
    let histogram = LuminanceHistogram {
        bins: [0; LUMINANCE_HISTOGRAM_BINS],
        pre_exposure: 1.0,
    };
    for luminance in [0.25f32, 1.0, 4.0, 1000.0] {
        let middle = histogram
            .bin_log2_luminance(luminance_bin(luminance))
            .unwrap();
        assert!(
            (middle - luminance.log2()).abs() <= BIN_STOPS / 2.0,
            "{luminance}"
        );
    }
    assert_eq!(histogram.bin_log2_luminance(0), None);
    assert_eq!(histogram.bin_log2_luminance(LUMINANCE_HISTOGRAM_BINS), None);
}

#[test]
fn a_bins_luminance_takes_the_pre_exposure_back_out() {
    let histogram = LuminanceHistogram {
        bins: [0; LUMINANCE_HISTOGRAM_BINS],
        pre_exposure: 0.25,
    };
    let bin = luminance_bin(1.0);
    let scene = histogram.bin_log2_luminance(bin).unwrap();
    assert!((scene - 2.0).abs() <= BIN_STOPS / 2.0, "{scene}");
}

#[test]
fn the_grid_keeps_the_views_proportions_within_its_most_points() {
    assert_eq!(luminance_grid(1920, 1080), (256, 144));
    assert_eq!(luminance_grid(3840, 2160), (256, 144));
    assert_eq!(luminance_grid(64, 32), (64, 32));
    assert_eq!(luminance_grid(1080, 1920), (81, 144));
    assert_eq!(luminance_grid(10_000, 10), (256, 1));
    assert_eq!(luminance_grid(0, 0), (1, 1));
}

#[test]
fn a_histogram_reads_its_bins_little_endian() {
    let bytes: Vec<u8> = (0..LUMINANCE_HISTOGRAM_BINS as u32)
        .flat_map(|bin| bin.to_le_bytes())
        .collect();
    let histogram = LuminanceHistogram::from_bytes(&bytes, 0.5).unwrap();
    assert_eq!(histogram.bins[0], 0);
    assert_eq!(histogram.bins[255], 255);
    assert_eq!(histogram.count(), (0..256u64).sum::<u64>());
    assert_eq!(histogram.pre_exposure, 0.5);
    assert_eq!(LuminanceHistogram::from_bytes(&bytes[4..], 1.0), None);
    assert_eq!(LuminanceHistogram::from_bytes(&bytes[..1023], 1.0), None);
}

#[test]
fn the_meter_measures_nothing_without_its_pipeline() {
    let mut graph = RenderGraph::new(64, 64);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float);
    });
    ExposureMeterFeature.build(&mut graph, &World::new());
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("present", |builder| {
        builder.read("hdr");
        builder.write_to("swapchain");
    });
    graph.set_output("swapchain");
    let compiled = graph.compile().unwrap();
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        vec!["scene", "present"]
    );
}

fn histogram(points: &[(f32, u32)], pre_exposure: f32) -> LuminanceHistogram {
    let mut histogram = LuminanceHistogram {
        bins: [0; LUMINANCE_HISTOGRAM_BINS],
        pre_exposure,
    };
    for &(luminance, weight) in points {
        histogram.bins[luminance_bin(luminance * pre_exposure)] += weight;
    }
    histogram
}

fn near(actual: Option<f32>, expected: f32) -> bool {
    actual.is_some_and(|actual| (actual - expected).abs() <= BIN_STOPS / 2.0)
}

#[test]
fn the_average_leaves_the_darkest_and_brightest_points_out() {
    assert_eq!(histogram(&[], 1.0).average_log2_luminance(0.1, 0.9), None);

    // Half the view at a quarter and half at four average to one.
    let split = histogram(&[(0.25, 50), (4.0, 50)], 1.0);
    assert!(near(split.average_log2_luminance(0.1, 0.9), 0.0));
    // Black points and a bright light past the shares do not move it.
    let mixed = histogram(&[(0.0, 10), (1.0, 80), (65_000.0, 10)], 1.0);
    assert!(near(mixed.average_log2_luminance(0.1, 0.9), 0.0));
    let with_black = mixed.average_log2_luminance(0.0, 0.9).unwrap();
    assert!(
        with_black < -1.0,
        "black counts once no dark share is left out"
    );

    // The pre-exposure comes back out, and black counts at the darkest bin.
    let dim = histogram(&[(4.0, 100)], 0.25);
    assert!(near(dim.average_log2_luminance(0.1, 0.9), 2.0));
    let black = histogram(&[(0.0, 4)], 0.5);
    assert_eq!(
        black.average_log2_luminance(0.1, 0.9),
        Some(LUMINANCE_HISTOGRAM_MIN_LOG2 + 1.0)
    );
    // Shares out of order or out of range still average a point.
    assert!(near(split.average_log2_luminance(0.9, 0.1), 2.0));
    assert!(near(split.average_log2_luminance(f32::NAN, 2.0), 0.0));
}

#[test]
fn metering_weighs_the_points_by_their_distance_from_the_centre() {
    let size = Vec2::new(200.0, 100.0);
    let centre = Vec2::splat(0.5);
    let corner = Vec2::new(0.01, 0.01);
    assert_eq!(metering_weight(ExposureMetering::Average, corner, size), 1);
    assert_eq!(
        metering_weight(ExposureMetering::CenterWeighted, centre, size),
        16
    );
    assert_eq!(
        metering_weight(ExposureMetering::CenterWeighted, corner, size),
        1
    );
    // Halfway to the shorter edge counts a quarter of the falloff.
    let halfway = Vec2::new(0.5, 0.75);
    assert_eq!(
        metering_weight(ExposureMetering::CenterWeighted, halfway, size),
        4
    );
    // The spot is a circle in pixels, a fifth of half the shorter side.
    assert_eq!(metering_weight(ExposureMetering::Spot, centre, size), 1);
    let inside = Vec2::new(0.5 + 9.0 / 200.0, 0.5);
    let outside = Vec2::new(0.5 + 11.0 / 200.0, 0.5);
    assert_eq!(metering_weight(ExposureMetering::Spot, inside, size), 1);
    assert_eq!(metering_weight(ExposureMetering::Spot, outside, size), 0);
}

fn render_camera(world: &mut World, exposure: ExposureSettings) -> Entity {
    world.register_component::<Camera3D>("Camera3D");
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera3D {
            exposure,
            ..Camera3D::default()
        },
    );
    world.insert_resource(CurrentRenderCamera {
        entity: Some(entity),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    entity
}

#[test]
fn only_the_views_of_automatic_cameras_measure() {
    let mut world = World::new();
    assert_eq!(automatic_metering(&world), None);
    let spot = ExposureSettings {
        mode: Some(ExposureMode::Automatic),
        metering: ExposureMetering::Spot,
        ..ExposureSettings::default()
    };
    render_camera(&mut world, spot);
    assert_eq!(automatic_metering(&world), Some(ExposureMetering::Spot));

    // A camera that sets no mode measures when the project's is Automatic.
    render_camera(&mut world, ExposureSettings::default());
    assert_eq!(automatic_metering(&world), None);
    world.insert_resource(RenderPipelineSettings {
        default_camera3d_exposure_mode: ExposureMode::Automatic,
        ..RenderPipelineSettings::default()
    });
    assert_eq!(automatic_metering(&world), Some(ExposureMetering::Average));
    let physical = ExposureSettings {
        mode: Some(ExposureMode::Physical),
        ..ExposureSettings::default()
    };
    render_camera(&mut world, physical);
    assert_eq!(automatic_metering(&world), None);
}

#[test]
fn automatic_exposure_requests_frames_while_waiting_for_its_first_measurement() {
    use acacia_gpu::TexturePool;
    use acacia_render::{FrameTargetKind, RenderConvergence, ViewShape, ViewTarget};
    let mut world = World::new();
    let camera = render_camera(
        &mut world,
        ExposureSettings {
            mode: Some(ExposureMode::Automatic),
            ..Default::default()
        },
    );
    let mut store = ViewHistoryStore::default();
    let history = store.begin(
        ViewKey {
            camera: Some(camera),
            kind: Some(CameraSourceKind::Camera3D),
            target: ViewTarget::Frame(FrameTargetKind::GameView),
        },
        ViewShape {
            render_size: (64, 64),
            output_size: (64, 64),
            renderer: None,
        },
        None,
        &mut TexturePool::new(),
    );
    let convergence = history.state().get_or_default::<RenderConvergence>();
    world.insert_resource(history);
    let mut graph = RenderGraph::new(64, 64);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float)
    });
    ExposureMeterFeature.build(&mut graph, &world);
    assert!(
        !convergence.is_converged(),
        "a meter without a result needs another frame"
    );
}

#[test]
fn exposure_stops_requesting_frames_at_meter_precision_or_with_adaptation_disabled() {
    let mut exposure = acacia_render3d::CameraExposure {
        mode: ExposureMode::Automatic,
        settings: ExposureSettings::default(),
        ev100: 3.0,
        pre_exposure: 1.0,
    };
    assert!(!exposure_is_adapting(exposure, 0.01));
    assert!(exposure_is_adapting(exposure, 1.0));
    assert!(exposure_is_adapting(exposure, -1.0));
    exposure.settings.dark_to_light_speed = 0.0;
    assert!(!exposure_is_adapting(exposure, 1.0));
    assert!(exposure_is_adapting(exposure, -1.0));
    exposure.settings.light_to_dark_speed = 0.0;
    assert!(!exposure_is_adapting(exposure, -1.0));
}
