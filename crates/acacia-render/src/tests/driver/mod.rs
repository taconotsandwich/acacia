use acacia_app::RenderLayerMask;
use acacia_core::engine::EntityBits;

use super::*;

mod cameras;
#[cfg(feature = "profiler")]
pub(super) mod cpu_spans;
mod frame_passes;
mod pipeline_frame;
mod preparation;
mod renderer_errors;

#[test]
fn driver_noops_without_gpu() {
    let mut world = World::new();
    world.insert_resource(RhiRenderGraph::new(64, 64));
    world.insert_resource(AcaciaRenderer::new());

    render_pipeline_system(&mut world);

    assert_eq!(world.resource::<RhiRenderGraph>().pass_count(), 0);
}

#[test]
fn full_viewport_covers_target() {
    assert!(viewport_covers_target(
        crate::engine::viewport_pixel_rect(CameraViewport::FULL, 1920, 1080),
        1920,
        1080,
    ));
}

#[test]
fn partial_viewport_does_not_cover_target() {
    let viewport = crate::engine::viewport_pixel_rect(
        CameraViewport {
            x: 0.25,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        },
        1920,
        1080,
    );
    assert!(!viewport_covers_target(viewport, 1920, 1080));
}

#[test]
fn half_render_scale_sets_scaled_graph_extent_and_native_output_rect() {
    let mut graph = RhiRenderGraph::new(1, 1);
    let viewport = crate::engine::viewport_pixel_rect(CameraViewport::FULL, 1920, 1080);
    let settings = RenderTargetSettings {
        render_scale: 0.5,
        ..Default::default()
    };

    configure_graph_extents(&mut graph, viewport, &settings, u32::MAX);

    assert_eq!(graph.viewport_rect(), (0, 0, 960, 540));
    assert_eq!(graph.native_output_rect(), (0, 0, 1920, 1080));
}

#[test]
fn unit_render_scale_leaves_both_graph_extents_native() {
    let mut graph = RhiRenderGraph::new(1, 1);
    let viewport = crate::engine::viewport_pixel_rect(CameraViewport::FULL, 1920, 1080);
    configure_graph_extents(&mut graph, viewport, &RenderTargetSettings::default(), u32::MAX);

    assert_eq!(graph.viewport_rect(), (0, 0, 1920, 1080));
    assert_eq!(graph.native_output_rect(), (0, 0, 1920, 1080));
}

#[test]
fn a_render_scale_past_the_device_limit_sizes_the_graph_within_it() {
    let mut graph = RhiRenderGraph::new(1, 1);
    let viewport = crate::engine::viewport_pixel_rect(CameraViewport::FULL, 1920, 1080);
    let settings = RenderTargetSettings {
        render_scale: 10.0,
        ..Default::default()
    };

    configure_graph_extents(&mut graph, viewport, &settings, 16_384);

    assert_eq!(graph.viewport_rect(), (0, 0, 16_384, 9_216));
    assert_eq!(graph.native_output_rect(), (0, 0, 1920, 1080));
}

struct PassFeature(&'static str);

impl crate::feature::AcaciaRenderFeature for PassFeature {
    fn id(&self) -> &'static str {
        self.0
    }

    fn name(&self) -> &str {
        self.0
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.add_pass(self.0, |_| {});
        });
    }
}

impl crate::engine::NativeRenderFeature for PassFeature {}

fn pipeline_of(pass: &'static str) -> AcaciaRenderer {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(PassFeature(pass)));
    pipeline
}

fn frame_target() -> FrameTarget {
    FrameTarget::imported(
        crate::frame_target::FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        64,
        64,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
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
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);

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
fn renderer_resolution_and_output_choose_the_same_project_default() {
    use acacia_core::AssetReferenceResolution;
    let mut world = World::new();
    world.insert_resource(pipeline_of("live"));
    let explicit = AssetId::from_stable_name("explicit-renderer");
    let project = AssetId::from_stable_name("project-renderer");
    let missing = AssetId::from_stable_name("missing-renderer");
    let mut renderers = CameraRenderers::default();
    renderers.insert(explicit, pipeline_of("explicit"));
    renderers.insert(project, pipeline_of("project"));
    renderers.insert_kind(CameraSourceKind::Camera2D, pipeline_of("builtin"));
    renderers.set_default(CameraSourceKind::Camera2D, project);
    world.insert_resource(renderers);
    for (assigned, resolution, feature) in [
        (Some(explicit), AssetReferenceResolution::Assigned(explicit), "explicit"),
        (None, AssetReferenceResolution::ProjectDefault(project), "project"),
        (
            Some(missing),
            AssetReferenceResolution::ProjectDefault(project),
            "project",
        ),
    ] {
        assert_eq!(
            world
                .resource::<CameraRenderers>()
                .resolve(assigned, Some(CameraSourceKind::Camera2D)),
            resolution
        );
        assert!(with_output_pipeline(
            &world,
            assigned,
            Some(CameraSourceKind::Camera2D),
            |pipeline| pipeline.has_feature(feature)
        ));
    }
}

#[test]
fn a_frame_knows_each_target_an_output_drew_into() {
    let mut world = World::new();
    world.insert_resource(pipeline_of("live"));
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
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

/// The cameras the outputs were prepared for, in order.
#[derive(Default)]
struct PreparedCameras(Vec<CurrentRenderCamera>);

impl Resource for PreparedCameras {}

fn record_prepared_camera(world: &mut World) {
    let camera = *world.resource::<CurrentRenderCamera>();
    world.resource_mut::<PreparedCameras>().0.push(camera);
}

/// Adds its pass only to the graph of an output prepared for its camera.
struct PreparedFeature;

impl crate::feature::AcaciaRenderFeature for PreparedFeature {
    fn id(&self) -> &'static str {
        "prepared"
    }

    fn name(&self) -> &str {
        "prepared"
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let current = world.get_resource::<CurrentRenderCamera>().map(|c| *c);
            if current.is_some() && world.resource::<PreparedCameras>().0.last() == current.as_ref() {
                graph.add_pass("prepared", |_| {});
            }
        });
    }
}

impl crate::engine::NativeRenderFeature for PreparedFeature {}

#[test]
fn each_output_is_prepared_for_its_camera_before_its_graph_is_built() {
    use crate::camera_source::CameraSourceKind;

    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(PreparedFeature));
    world.insert_resource(pipeline);
    world.insert_resource(PreparedCameras::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], record_prepared_camera);
    world.insert_resource(preparers);
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
    let camera = Entity::new(3, 1);

    for output in [
        RenderOutputDescriptor {
            camera_entity: Some(camera),
            kind: Some(CameraSourceKind::Camera3D),
            culling_mask: RenderLayerMask::new(0b10),
            ..Default::default()
        },
        RenderOutputDescriptor::default(),
    ] {
        frame.render_output(&mut world, output.clone());
        assert_eq!(
            frame.graph.pass(0).map(|pass| pass.name.as_str()),
            Some("prepared"),
            "{output:?}"
        );
    }
    assert_eq!(
        world.resource::<PreparedCameras>().0,
        [
            CurrentRenderCamera {
                entity: Some(camera),
                is_main: true,
                target_texture: None,
                kind: Some(CameraSourceKind::Camera3D),
                culling_mask: 0b10,
            },
            CurrentRenderCamera {
                entity: None,
                is_main: true,
                target_texture: None,
                kind: None,
                culling_mask: u32::MAX,
            },
        ]
    );
}

/// Adds its pass only to the graphs of the outputs that draw the features
/// that draw once per frame: into the frame target itself when
/// `into_frame_target`, and into the output's view otherwise.
struct OncePerFrameFeature {
    into_frame_target: bool,
}

impl crate::feature::AcaciaRenderFeature for OncePerFrameFeature {
    fn id(&self) -> &'static str {
        "once"
    }

    fn name(&self) -> &str {
        "once"
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.add_pass("once", |_| {});
        });
    }

    fn draws_once_per_frame(&self) -> bool {
        true
    }
}

impl crate::engine::NativeRenderFeature for OncePerFrameFeature {
    fn produces(&self) -> Vec<crate::feature::PipelineSlot> {
        let target = if self.into_frame_target {
            crate::FRAME_TARGET_GRAPH_OUTPUT
        } else {
            "ldr"
        };
        vec![crate::feature::PipelineSlot::Color(target.into())]
    }
}

fn has_pass(graph: &RhiRenderGraph, name: &str) -> bool {
    (0..graph.pass_count()).any(|index| graph.pass(index).is_some_and(|pass| pass.name == name))
}

/// The renderer whose pipeline draws its feature that draws once per frame
/// into the frame target itself.
fn into_frame_target_renderer() -> AssetId {
    AssetId::from_stable_name("driver.once_into_frame_target")
}

/// A world whose live pipeline draws a feature once per frame into the
/// output's view, whose Camera2D pipeline has no such feature, and whose
/// [`into_frame_target_renderer`] draws one into the frame target itself.
fn once_per_frame_world() -> World {
    let mut world = World::new();
    let mut live = pipeline_of("live");
    live.add_feature(Box::new(OncePerFrameFeature {
        into_frame_target: false,
    }));
    world.insert_resource(live);
    let mut renderers = CameraRenderers::default();
    renderers.insert_kind(CameraSourceKind::Camera2D, pipeline_of("camera2d"));
    let mut into_frame_target = pipeline_of("into_frame_target");
    into_frame_target.add_feature(Box::new(OncePerFrameFeature {
        into_frame_target: true,
    }));
    renderers.insert(into_frame_target_renderer(), into_frame_target);
    world.insert_resource(renderers);
    world
}

fn camera_output(id: u32, kind: CameraSourceKind, viewport: CameraViewport) -> RenderOutputDescriptor {
    RenderOutputDescriptor {
        camera_entity: Some(Entity::new(id, 1)),
        viewport,
        kind: Some(kind),
        ..Default::default()
    }
}

fn half(x: f32) -> CameraViewport {
    CameraViewport {
        x,
        width: 0.5,
        ..CameraViewport::FULL
    }
}

/// Which of `outputs` draw the features that draw once per frame, in a frame
/// that plans them when `planned`.
fn draws_once(world: &mut World, outputs: &[RenderOutputDescriptor], planned: bool) -> Vec<bool> {
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(world, &mut graph, &target, &settings);
    if planned {
        frame.plan(world, outputs.iter().map(PlannedOutput::from));
    }
    outputs
        .iter()
        .map(|output| {
            frame.render_output(world, output.clone());
            has_pass(frame.graph, "once")
        })
        .collect()
}

#[test]
fn a_planned_frame_draws_its_once_per_frame_features_in_the_last_output_covering_the_target() {
    let mut world = once_per_frame_world();
    // A Camera3D on part of the target, then a Camera2D whose pipeline has no
    // such feature, render after the last Camera3D covering it.
    let outputs = [
        camera_output(1, CameraSourceKind::Camera3D, CameraViewport::FULL),
        camera_output(2, CameraSourceKind::Camera3D, CameraViewport::FULL),
        camera_output(3, CameraSourceKind::Camera3D, half(0.5)),
        camera_output(4, CameraSourceKind::Camera2D, CameraViewport::FULL),
    ];
    assert_eq!(draws_once(&mut world, &outputs, true), [false, true, false, false]);
    assert_eq!(draws_once(&mut world, &outputs[2..], true), [true, false]);
    assert_eq!(draws_once(&mut world, &outputs, false), [true, true, true, false]);
}

#[test]
fn a_split_frame_draws_its_once_per_frame_features_in_each_part() {
    let mut world = once_per_frame_world();
    let split = [
        camera_output(1, CameraSourceKind::Camera3D, half(0.0)),
        camera_output(2, CameraSourceKind::Camera3D, half(0.5)),
    ];
    // Each half draws the features into its own view.
    assert_eq!(draws_once(&mut world, &split, true), [true, true]);
    // Drawn into the frame target itself, they cover it from either half.
    let into_frame_target = split.map(|output| RenderOutputDescriptor {
        renderer: Some(into_frame_target_renderer()),
        ..output
    });
    assert_eq!(draws_once(&mut world, &into_frame_target, true), [false, true]);
}

/// Draws the scene into a texture the graph allocates, then composites it
/// into the frame target.
struct SceneThenComposite;

impl crate::feature::AcaciaRenderFeature for SceneThenComposite {
    fn id(&self) -> &'static str {
        "scene_then_composite"
    }

    fn name(&self) -> &str {
        "scene then composite"
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.add_pass("scene", |builder| {
                builder.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
                builder.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
            });
            graph.add_pass("composite", |builder| {
                builder.read("hdr");
                builder.write_to(crate::frame_target::FRAME_TARGET_GRAPH_OUTPUT);
            });
        });
    }
}

impl crate::engine::NativeRenderFeature for SceneThenComposite {}

#[test]
fn a_partial_viewport_keeps_the_target_but_clears_the_textures_its_graph_allocates() {
    use acacia_rhi::LoadOp;

    use crate::pass::PassId;

    let clear = acacia_rhi::Color {
        r: 0.1,
        g: 0.2,
        b: 0.3,
        a: 1.0,
    };
    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(SceneThenComposite));
    world.insert_resource(pipeline);
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);

    for (viewport, clears_target) in [(CameraViewport::FULL, true), (half(0.5), false)] {
        frame.render_output(
            &mut world,
            RenderOutputDescriptor {
                viewport,
                color_clear: Some(clear),
                ..Default::default()
            },
        );
        let graph = &frame.graph;
        let hdr = graph.resource_id("hdr").expect("the scene texture");
        let output = graph.resource_id(target.output_resource()).expect("the frame target");
        assert_eq!(
            graph.color_load(PassId(0), hdr),
            LoadOp::Clear(clear),
            "the scene texture, viewport {viewport:?}"
        );
        let target_load = if clears_target {
            LoadOp::Clear(clear)
        } else {
            LoadOp::Load
        };
        assert_eq!(
            graph.color_load(PassId(1), output),
            target_load,
            "the frame target, viewport {viewport:?}"
        );
        assert!(
            world.resource::<CurrentRenderCameraOutput>().clears_color,
            "the camera clears its own view, viewport {viewport:?}"
        );
    }
}

mod view_history;

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
mod zones;

mod capture;

#[test]
fn dont_clear_loads_imported_output_but_initializes_its_scratch_attachments() {
    use crate::pass::PassId;
    use acacia_rhi::{Color, LoadOp};

    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(SceneThenComposite));
    world.insert_resource(pipeline);
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
    for viewport in [CameraViewport::FULL, half(0.5)] {
        frame.render_output(
            &mut world,
            RenderOutputDescriptor {
                viewport,
                color_clear: None,
                clear_depth: false,
                clear_mode: crate::camera::CameraClearMode::DontClear,
                ..Default::default()
            },
        );
        let graph = &frame.graph;
        let hdr = graph.resource_id("hdr").unwrap();
        let depth = graph.resource_id("depth").unwrap();
        let output = graph.resource_id(target.output_resource()).unwrap();
        assert_eq!(graph.color_clear(), None, "DontClear has no authored background");
        assert!(graph.clears_color("hdr") && !graph.clears_color(target.output_resource()));
        assert_eq!(graph.color_load(PassId(0), hdr), LoadOp::Clear(Color::BLACK));
        assert_eq!(graph.depth_load(PassId(0), depth), LoadOp::Clear(1.0));
        assert_eq!(graph.color_load(PassId(1), output), LoadOp::Load);
        let policy = world.resource::<CurrentRenderCameraOutput>();
        assert!(!policy.clears_color && !policy.clears_depth);
    }
}

#[test]
fn inter_output_work_compiles_without_an_output_and_restores_the_view_graph_after_error() {
    let mut world = World::new();
    world.insert_resource(pipeline_of("ordinary"));
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
    let mut compiled = None;
    let result = frame.execute_graph(&mut world, |graph, _| {
        graph.add_compute_pass("inter_output", |builder| {
            builder.set_side_effect();
        });
        compiled = Some(graph.compile());
    });
    // This CPU fixture deliberately has no GPU resource pools. The graph must
    // still be valid, and that execution error must leave an ordinary view graph.
    assert!(result.is_err());
    let compiled = compiled
        .unwrap()
        .expect("inter-output compute work has no output target");
    assert_eq!(compiled.live_passes.len(), 1);
    assert!(!frame.graph.is_frame_scoped());
    frame.render_output(&mut world, RenderOutputDescriptor::default());
    assert!(!frame.graph.is_frame_scoped());
    assert!(!world.resource::<CurrentRenderCameraOutput>().capture);
}

#[test]
fn output_render_extent_resolves_target_viewport_and_render_scale() {
    let mut world = World::new();
    let descriptor = RenderOutputDescriptor::default();
    assert_eq!(output_render_extent(&mut world, &descriptor), None);

    world.insert_resource(FrameTarget::imported(
        crate::frame_target::FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        200,
        100,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    ));
    world.insert_resource(RenderTargetSettings {
        render_scale: 0.5,
        ..Default::default()
    });
    assert_eq!(output_render_extent(&mut world, &descriptor), Some((100, 50)));

    let partial = RenderOutputDescriptor {
        viewport: CameraViewport {
            x: 0.25,
            y: 0.5,
            width: 0.5,
            height: 0.25,
        },
        ..Default::default()
    };
    assert_eq!(output_render_extent(&mut world, &partial), Some((50, 13)));

    let capture = RenderOutputDescriptor {
        capture: true,
        ..partial.clone()
    };
    assert_eq!(output_render_extent(&mut world, &capture), Some((100, 25)));

    let virtual_extent = RenderOutputDescriptor {
        render_extent: Some((64, 36)),
        ..partial
    };
    assert_eq!(output_render_extent(&mut world, &virtual_extent), Some((64, 36)));

    let virtual_capture = RenderOutputDescriptor {
        capture: true,
        ..virtual_extent
    };
    assert_eq!(output_render_extent(&mut world, &virtual_capture), Some((100, 25)));

    let missing_texture = RenderOutputDescriptor {
        target_texture: Some(99),
        ..Default::default()
    };
    assert_eq!(output_render_extent(&mut world, &missing_texture), None);
}

#[test]
fn explicit_render_extent_and_clears_target_configure_letterboxed_output_graph() {
    use acacia_rhi::LoadOp;

    use crate::pass::PassId;

    let clear = acacia_rhi::Color {
        r: 0.05,
        g: 0.1,
        b: 0.15,
        a: 1.0,
    };
    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(SceneThenComposite));
    world.insert_resource(pipeline);
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings {
        render_scale: 0.5,
        ..Default::default()
    };
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);

    frame.render_output(
        &mut world,
        RenderOutputDescriptor::default()
            .with_viewport(CameraViewport {
                x: 0.0,
                y: 0.125,
                width: 1.0,
                height: 0.75,
            })
            .with_color_clear(Some(clear))
            .with_clears_target(true)
            .with_render_extent(Some((32, 24))),
    );

    assert_eq!(frame.graph.native_output_rect(), (0, 8, 64, 48));
    assert_eq!(frame.graph.viewport_rect(), (0, 8, 32, 24));
    let output = frame.graph.resource_id(target.output_resource()).unwrap();
    assert_eq!(frame.graph.color_load(PassId(1), output), LoadOp::Clear(clear));
}

#[test]
fn render_extent_above_device_limit_clamps_proportionally_without_panicking() {
    use crate::frame_target::{FrameTargetDescriptor, FrameTargetKind};

    struct ComputeScratchFeature;

    impl crate::feature::AcaciaRenderFeature for ComputeScratchFeature {
        fn id(&self) -> &'static str {
            "compute_scratch"
        }

        fn name(&self) -> &str {
            "compute scratch"
        }

        fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
            let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
                graph.add_compute_pass("compute_scratch", |builder| {
                    builder.write_color("scratch", acacia_rhi::TextureFormat::Rgba8Unorm);
                    builder.set_side_effect();
                    builder.set_compute_execute(|_, _| {});
                });
            });
        }
    }

    impl crate::engine::NativeRenderFeature for ComputeScratchFeature {}

    let crate::timestamp_test_support::Fixture { gpu, raw: _raw } =
        crate::timestamp_test_support::Fixture::with_resources();
    let limit = gpu.limits().max_texture_dimension_2d;
    let mut textures = TextureStore::new();
    let target = FrameTargetDescriptor::new(
        FrameTargetKind::Swapchain,
        "oversized_reference_test",
        64,
        64,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    )
    .create(&gpu, &mut textures);

    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(BufferStore::new());
    world.insert_resource(TexturePool::new());
    world.insert_resource(BufferPool::new());
    world.insert_resource(PipelineCache::new());
    world.insert_resource(BindGroupStore::new());
    world.insert_resource(SamplerCache::new());
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(ComputeScratchFeature));
    world.insert_resource(pipeline);
    world.insert_resource(target.clone());

    let oversized = RenderOutputDescriptor::default().with_render_extent(Some((limit.saturating_mul(2), limit)));
    assert_eq!(output_render_extent(&mut world, &oversized), Some((limit, limit / 2)));

    let mut graph = RhiRenderGraph::new(64, 64);
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
    assert!(frame.render_output(&mut world, oversized));
    assert_eq!(frame.graph.viewport_rect(), (0, 0, limit, limit / 2));
}

#[derive(Default)]
struct GuardedPrepareCount(usize);

impl Resource for GuardedPrepareCount {}

fn increment_guarded_prepare_count(world: &mut World) {
    world.resource_mut::<GuardedPrepareCount>().0 += 1;
}

struct ConditionalFeature {
    id: &'static str,
    active: bool,
    draws: bool,
}

impl crate::feature::AcaciaRenderFeature for ConditionalFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}

    fn is_active(&self) -> bool {
        self.active
    }
}

impl crate::engine::NativeRenderFeature for ConditionalFeature {
    fn draws_in_output(&self, _world: &World) -> bool {
        self.draws
    }
}

#[test]
fn feature_gated_output_preparers_run_only_when_their_feature_draws() {
    let mut world = World::new();
    world.insert_resource(GuardedPrepareCount::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&["guarded"], increment_guarded_prepare_count);
    world.insert_resource(preparers);
    let target = frame_target();
    let settings = RenderTargetSettings::default();

    let mut run_with_pipeline = |pipeline: AcaciaRenderer| {
        world.insert_resource(pipeline);
        let mut graph = RhiRenderGraph::new(64, 64);
        let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
        frame.render_output(&mut world, RenderOutputDescriptor::default());
        world.resource::<GuardedPrepareCount>().0
    };

    assert_eq!(run_with_pipeline(pipeline_of("other")), 0);

    let mut disabled = AcaciaRenderer::new();
    disabled.add_feature(Box::new(ConditionalFeature {
        id: "guarded",
        active: true,
        draws: true,
    }));
    disabled.set_feature_enabled("guarded", false);
    assert_eq!(run_with_pipeline(disabled), 0);

    let mut inactive = AcaciaRenderer::new();
    inactive.add_feature(Box::new(ConditionalFeature {
        id: "guarded",
        active: false,
        draws: true,
    }));
    assert_eq!(run_with_pipeline(inactive), 0);

    let mut not_drawn = AcaciaRenderer::new();
    not_drawn.add_feature(Box::new(ConditionalFeature {
        id: "guarded",
        active: true,
        draws: false,
    }));
    assert_eq!(run_with_pipeline(not_drawn), 0);

    let mut active_drawing = AcaciaRenderer::new();
    active_drawing.add_feature(Box::new(ConditionalFeature {
        id: "guarded",
        active: true,
        draws: true,
    }));
    assert_eq!(run_with_pipeline(active_drawing), 1);
}
