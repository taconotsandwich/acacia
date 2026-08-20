use super::*;

#[test]
fn driver_noops_without_gpu() {
    let mut world = World::new();
    world.insert_resource(RenderGraph::new(64, 64));
    world.insert_resource(RenderPipeline::new());

    render_pipeline_system(&mut world);

    assert_eq!(world.resource::<RenderGraph>().pass_count(), 0);
}

#[test]
fn full_viewport_covers_target() {
    assert!(viewport_covers_target(
        CameraViewport::FULL.pixel_rect(1920, 1080),
        1920,
        1080,
    ));
}

#[test]
fn partial_viewport_does_not_cover_target() {
    let viewport = CameraViewport {
        x: 0.25,
        y: 0.0,
        width: 0.5,
        height: 1.0,
    }
    .pixel_rect(1920, 1080);
    assert!(!viewport_covers_target(viewport, 1920, 1080));
}

#[test]
fn half_render_scale_sets_scaled_graph_extent_and_native_output_rect() {
    let mut graph = RenderGraph::new(1, 1);
    let viewport = CameraViewport::FULL.pixel_rect(1920, 1080);
    let settings = RenderTargetSettings {
        render_scale: 0.5,
        ..Default::default()
    };

    configure_graph_extents(&mut graph, viewport, &settings);

    assert_eq!(graph.viewport_rect(), (0, 0, 960, 540));
    assert_eq!(graph.native_output_rect(), (0, 0, 1920, 1080));
}

#[test]
fn unit_render_scale_leaves_both_graph_extents_native() {
    let mut graph = RenderGraph::new(1, 1);
    let viewport = CameraViewport::FULL.pixel_rect(1920, 1080);

    configure_graph_extents(&mut graph, viewport, &RenderTargetSettings::default());

    assert_eq!(graph.viewport_rect(), (0, 0, 1920, 1080));
    assert_eq!(graph.native_output_rect(), (0, 0, 1920, 1080));
}

#[test]
fn outdoor_exposure_round_trips_clear_color() {
    let authored = acacia_gpu::api::Color {
        r: 0.05,
        g: 0.55,
        b: 0.65,
        a: 1.0,
    };
    let exposure_multiplier = 2.5431e-5;
    let scene_referred = scene_referred_clear(authored, exposure_multiplier);
    let exposure_multiplier = f64::from(exposure_multiplier);

    assert!((scene_referred.r * exposure_multiplier - authored.r).abs() <= 1e-6);
    assert!((scene_referred.g * exposure_multiplier - authored.g).abs() <= 1e-6);
    assert!((scene_referred.b * exposure_multiplier - authored.b).abs() <= 1e-6);
    assert_eq!(scene_referred.a, 1.0);
}

#[test]
fn neutral_exposure_leaves_clear_color_unchanged() {
    let color = acacia_gpu::api::Color {
        r: 0.05,
        g: 0.55,
        b: 0.65,
        a: 0.75,
    };

    assert_eq!(scene_referred_clear(color, 1.0), color);
}

#[test]
fn unusable_exposure_leaves_clear_color_unchanged() {
    let color = acacia_gpu::api::Color {
        r: 0.05,
        g: 0.55,
        b: 0.65,
        a: 0.75,
    };

    for exposure_multiplier in [0.0, -0.25, f32::NAN] {
        assert_eq!(
            scene_referred_clear(color, exposure_multiplier),
            color,
            "multiplier {exposure_multiplier:?} should leave color unchanged"
        );
    }
}
