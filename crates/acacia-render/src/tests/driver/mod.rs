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

struct PassFeature(&'static str);

impl crate::feature::RenderFeature for PassFeature {
    fn id(&self) -> &'static str {
        self.0
    }

    fn name(&self) -> &str {
        self.0
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        graph.add_pass(self.0, |_| {});
    }
}

fn pipeline_of(pass: &'static str) -> RenderPipeline {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(PassFeature(pass)));
    pipeline
}

fn frame_target() -> FrameTarget {
    FrameTarget::imported(
        crate::frame_target::FrameTargetKind::Swapchain,
        TextureHandle::PLACEHOLDER,
        64,
        64,
        acacia_gpu::TextureFormat::Rgba8UnormSrgb,
    )
}

#[test]
fn an_output_draws_through_its_camera_kinds_pipeline_unless_its_renderer_has_one() {
    use crate::camera_source::CameraSourceKind;

    let mut world = World::new();
    world.insert_resource(pipeline_of("live"));
    let renderer = AssetId::from_stable_name("driver.renderer");
    let mut renderers = CameraRenderers::default();
    renderers.insert(renderer, pipeline_of("renderer"));
    renderers.insert_kind(CameraSourceKind::Camera2D, pipeline_of("camera2d"));
    world.insert_resource(renderers);
    let mut graph = RenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderPipelineFrame {
        graph: &mut graph,
        frame_target: &target,
        target_settings: &settings,
        drawn_targets: Vec::new(),
    };

    for (kind, renderer, pass) in [
        (Some(CameraSourceKind::Camera2D), None, "camera2d"),
        (Some(CameraSourceKind::Camera2D), Some(renderer), "renderer"),
        (Some(CameraSourceKind::Camera3D), None, "live"),
        (None, None, "live"),
    ] {
        frame.render_output(
            &mut world,
            RenderOutputDescriptor {
                kind,
                renderer,
                ..Default::default()
            },
        );
        assert_eq!(
            frame.graph.pass(0).map(|pass| pass.name.as_str()),
            Some(pass),
            "kind {kind:?}, renderer {renderer:?}"
        );
    }
}

#[test]
fn a_frame_knows_each_target_an_output_drew_into() {
    let mut world = World::new();
    world.insert_resource(pipeline_of("live"));
    let mut graph = RenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderPipelineFrame {
        graph: &mut graph,
        frame_target: &target,
        target_settings: &settings,
        drawn_targets: Vec::new(),
    };
    assert!(!frame.has_drawn(None));

    frame.render_output(&mut world, RenderOutputDescriptor::default());
    // No render texture resolves without a GPU, so this output draws nothing.
    frame.render_output(
        &mut world,
        RenderOutputDescriptor {
            target_texture: Some(7),
            ..Default::default()
        },
    );

    assert!(frame.has_drawn(None));
    assert!(!frame.has_drawn(Some(7)));
}
