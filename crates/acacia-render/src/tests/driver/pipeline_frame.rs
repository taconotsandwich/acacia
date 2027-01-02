use acacia_core::engine::EntityBits;
use acacia_core::{Color, Matrix4x4};
use std::sync::{Arc, Mutex};

use acacia_app::RenderLayerMask;

use super::*;
use crate::config::assemble_default_renderers;
use crate::engine::{NativeRenderFeature, with_rhi_and_world};
use crate::error::RenderGraphError;
use crate::feature::RenderPassEvent;
use crate::frame_target::{FrameTargetDescriptor, FrameTargetKind};
use crate::render_graph::{ClearDesc, GraphTextureHandle, RenderGraph, RenderGraphContext};
use crate::script_feature::AcaciaRenderCamera;

fn camera_desc(id: u32, kind: CameraSourceKind, is_main: bool) -> RenderOutputDescriptor {
    RenderOutputDescriptor::new(Some(Entity::new(id, 1)), None)
        .with_kind(Some(kind))
        .with_is_main_camera(is_main)
}

fn three_cameras(_: &World) -> Vec<(i32, RenderOutputDescriptor)> {
    vec![
        (0, camera_desc(10, CameraSourceKind::Camera3D, false)),
        (1, camera_desc(20, CameraSourceKind::Camera3D, false)),
        (2, camera_desc(30, CameraSourceKind::Camera3D, true)),
    ]
}

fn render_camera_stub(world: &mut World, frame: &mut RenderFrame<'_>, output: RenderOutputDescriptor) {
    frame.render_output(world, output);
}

struct MockComputeFeature;

impl crate::feature::AcaciaRenderFeature for MockComputeFeature {
    fn id(&self) -> &'static str {
        "test::mock_compute"
    }

    fn name(&self) -> &str {
        "Mock Compute"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        let _ = with_rhi_and_world(graph, ctx, |rhi, _world| {
            rhi.add_compute_pass("mock_compute_pass", |b| {
                b.set_side_effect();
                b.set_compute_execute(|_, _| {});
            });
        });
    }
}

impl NativeRenderFeature for MockComputeFeature {}

pub(super) fn assembled_mock_world(target_kind: FrameTargetKind) -> (World, FrameTarget) {
    let crate::timestamp_test_support::Fixture { gpu, raw: _raw } =
        crate::timestamp_test_support::Fixture::with_resources();
    let mut textures = TextureStore::new();
    let target = FrameTargetDescriptor::new(
        target_kind,
        "pipeline_frame_test",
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
    world.insert_resource(RhiRenderGraph::new(64, 64));
    let mut live = AcaciaRenderer::new();
    live.add_feature(Box::new(MockComputeFeature));
    world.insert_resource(live);
    world.insert_resource(PreparedCameras::default());

    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], record_prepared_camera);
    world.insert_resource(preparers);

    let mut renderers = CameraRenderers::default();
    renderers.register_kind_cameras(
        CameraSourceKind::Camera3D,
        KindCameras::new(three_cameras, render_camera_stub),
    );
    renderers.register_kind_initializer(CameraSourceKind::Camera3D, |pipeline| {
        pipeline.add_feature(Box::new(MockComputeFeature));
    });
    world.insert_resource(renderers);
    assemble_default_renderers(&mut world).expect("default renderers must assemble");
    world.insert_resource(target.clone());
    (world, target)
}

fn rendered_entity_ids(world: &World) -> Vec<Option<u32>> {
    world
        .resource::<PreparedCameras>()
        .0
        .iter()
        .map(|camera| camera.entity.map(Entity::index))
        .collect()
}

struct DefaultPipeline;

impl AcaciaRenderPipeline for DefaultPipeline {}

#[test]
fn default_pipeline_trait_renders_cameras_in_default_order() {
    let (mut baseline_world, baseline_target) = assembled_mock_world(FrameTargetKind::Test);
    render_pipeline_system(&mut baseline_world);
    assert_eq!(baseline_target.render_failure(), None);

    let (mut custom_world, custom_target) = assembled_mock_world(FrameTargetKind::Test);
    install_render_pipeline(&mut custom_world, DefaultPipeline);
    render_pipeline_system(&mut custom_world);
    assert_eq!(custom_target.render_failure(), None);

    assert_eq!(rendered_entity_ids(&custom_world), [Some(10), Some(20), Some(30)]);
    assert_eq!(rendered_entity_ids(&custom_world), rendered_entity_ids(&baseline_world));
}

struct ReversingPipeline {
    seen_cameras: Arc<Mutex<Vec<Option<u32>>>>,
    unknown_result: Arc<Mutex<Option<bool>>>,
}

impl AcaciaRenderPipeline for ReversingPipeline {
    fn render(&mut self, frame: &mut AcaciaRenderPipelineFrame<'_>) {
        let cameras: Vec<AcaciaRenderCamera> = frame.cameras().to_vec();
        *self.seen_cameras.lock().unwrap() = cameras.iter().map(|c| c.entity().map(Entity::index)).collect();

        let unknown = AcaciaRenderCamera::new(64, 64).with_entity(Some(Entity::new(999, 1)));
        *self.unknown_result.lock().unwrap() = Some(frame.render_camera(&unknown));

        for camera in cameras.iter().rev() {
            assert!(frame.render_camera(camera));
        }
    }
}

#[test]
fn custom_rust_pipeline_controls_camera_order_and_rejects_unknown_camera() {
    let (mut world, target) = assembled_mock_world(FrameTargetKind::Test);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let unknown_result = Arc::new(Mutex::new(None));
    install_render_pipeline(
        &mut world,
        ReversingPipeline {
            seen_cameras: Arc::clone(&seen),
            unknown_result: Arc::clone(&unknown_result),
        },
    );

    render_pipeline_system(&mut world);

    assert_eq!(target.render_failure(), None);
    assert_eq!(*seen.lock().unwrap(), [Some(10), Some(20), Some(30)]);
    assert_eq!(*unknown_result.lock().unwrap(), Some(false));
    assert_eq!(rendered_entity_ids(&world), [Some(30), Some(20), Some(10)]);

    clear_render_pipeline_host(&mut world);
    world.resource_mut::<PreparedCameras>().0.clear();
    render_pipeline_system(&mut world);
    assert_eq!(rendered_entity_ids(&world), [Some(10), Some(20), Some(30)]);
}

struct ExecuteGraphPipeline {
    bad_graph_err: Arc<Mutex<Option<RenderGraphError>>>,
    valid_graph_result: Arc<Mutex<Option<Result<(), RenderGraphError>>>>,
}

impl AcaciaRenderPipeline for ExecuteGraphPipeline {
    fn render(&mut self, frame: &mut AcaciaRenderPipelineFrame<'_>) {
        *self.bad_graph_err.lock().unwrap() = frame
            .execute_graph(|graph, _ctx| {
                graph.add_raster_pass("bad", |pass| {
                    pass.write_color(GraphTextureHandle::INVALID)?;
                    Ok(())
                })
            })
            .err();

        assert!(frame.execute_graph(|_graph, _ctx| Ok(())).is_ok());

        *self.valid_graph_result.lock().unwrap() = Some(frame.execute_graph(|graph, _ctx| {
            let output = graph.frame_output().ok_or(RenderGraphError::InvalidHandle)?;
            graph.add_raster_pass("custom_frame_clear", |pass| {
                pass.write_color(output)?;
                pass.clear(ClearDesc::new().with_color(Color::BLUE.to_linear()))?;
                Ok(())
            })
        }));
    }
}

#[test]
fn custom_rust_pipeline_validates_and_records_render_graph_on_frame() {
    let (mut world, _target) = assembled_mock_world(FrameTargetKind::Test);
    // Remove pools so execute_graph builds and validates against the frame graph
    // without submitting a render pass to the compute-only mock device.
    world.remove_resource::<TexturePool>();
    let bad_err = Arc::new(Mutex::new(None));
    let valid_result = Arc::new(Mutex::new(None));
    install_render_pipeline(
        &mut world,
        ExecuteGraphPipeline {
            bad_graph_err: Arc::clone(&bad_err),
            valid_graph_result: Arc::clone(&valid_result),
        },
    );

    render_pipeline_system(&mut world);

    assert_eq!(*bad_err.lock().unwrap(), Some(RenderGraphError::InvalidHandle));
    assert!(matches!(
        *valid_result.lock().unwrap(),
        Some(Err(RenderGraphError::GpuFailure { .. }))
    ));
    let graph = world.resource::<RhiRenderGraph>();
    assert_eq!(graph.pass_count(), 1);
    assert_eq!(graph.pass(0).map(|pass| pass.name.as_str()), Some("custom_frame_clear"));
    assert!(
        rendered_entity_ids(&world).is_empty(),
        "custom pipeline skipped cameras and executed its own graph"
    );
}

struct PanickingPipeline;

impl AcaciaRenderPipeline for PanickingPipeline {
    fn render(&mut self, _frame: &mut AcaciaRenderPipelineFrame<'_>) {
        panic!("simulated pipeline override panic");
    }
}

struct FailingHostCallback;

impl RenderPipelineCallback for FailingHostCallback {
    fn render_frame(&self, _frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
        Err(RenderPipelineOverrideError::ExecutionAborted {
            detail: "managed Render threw InvalidOperationException".to_owned(),
        })
    }
}

#[test]
fn failing_override_falls_back_in_editor_views_and_records_diagnostic() {
    let (mut world, target) = assembled_mock_world(FrameTargetKind::EditorViewport);
    install_render_pipeline(&mut world, PanickingPipeline);

    render_pipeline_system(&mut world);

    assert_eq!(target.render_failure(), None);
    assert!(world.get_resource::<RhiRenderGraph>().is_some());
    assert_eq!(rendered_entity_ids(&world), [Some(10), Some(20), Some(30)]);

    let diagnostics = world.resource_mut::<RenderPipelineDiagnostics>().take();
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].fell_back_to_default);
    assert!(matches!(
        diagnostics[0].error,
        RenderPipelineOverrideError::Panicked { ref detail } if detail.contains("simulated pipeline override panic")
    ));
}

#[test]
fn failing_host_callback_fails_frame_under_fail_frame_policy() {
    let (mut world, target) = assembled_mock_world(FrameTargetKind::Swapchain);
    install_render_pipeline_host(&mut world, Arc::new(FailingHostCallback));

    render_pipeline_system(&mut world);

    assert!(target.render_result().is_err());
    assert!(world.get_resource::<RhiRenderGraph>().is_some());
    assert!(rendered_entity_ids(&world).is_empty());

    let diagnostics = world.resource_mut::<RenderPipelineDiagnostics>().take();
    assert_eq!(diagnostics.len(), 1);
    assert!(!diagnostics[0].fell_back_to_default);
    assert!(matches!(
        diagnostics[0].error,
        RenderPipelineOverrideError::ExecutionAborted { ref detail } if detail.contains("InvalidOperationException")
    ));
}

#[test]
fn explicit_fallback_policy_recovers_after_partial_override_work() {
    struct PartialThenAbort;

    impl RenderPipelineCallback for PartialThenAbort {
        fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
            let first = frame.cameras()[0].clone();
            assert!(frame.render_camera(&first));
            Err(RenderPipelineOverrideError::ExecutionAborted {
                detail: "failed after first camera".to_owned(),
            })
        }
    }

    let (mut world, target) = assembled_mock_world(FrameTargetKind::Test);
    world.insert_resource(RenderPipelineOverridePolicy::FallbackToDefault);
    install_render_pipeline_host(&mut world, Arc::new(PartialThenAbort));

    render_pipeline_system(&mut world);

    assert_eq!(target.render_failure(), None);
    let ids = rendered_entity_ids(&world);
    assert_eq!(ids, [Some(10), Some(10), Some(20), Some(30)]);
    let diagnostics_res = world.resource::<RenderPipelineDiagnostics>();
    let diagnostics = diagnostics_res.entries();
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].fell_back_to_default);
}

#[test]
fn frame_address_helpers_select_by_index_and_entity() {
    struct AddressHelperHost {
        out_of_range: Arc<Mutex<Option<Option<bool>>>>,
        by_index: Arc<Mutex<Option<Option<bool>>>>,
        by_entity: Arc<Mutex<Option<Option<bool>>>>,
    }

    impl RenderPipelineCallback for AddressHelperHost {
        fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
            *self.out_of_range.lock().unwrap() = Some(frame_render_camera_by_address(frame, Some(99), None, None));
            *self.by_index.lock().unwrap() = Some(frame_render_camera_by_address(frame, Some(2), None, None));
            *self.by_entity.lock().unwrap() = Some(frame_render_camera_by_address(
                frame,
                None,
                Some(Entity::new(10, 1)),
                Some(CameraSourceKind::Camera3D),
            ));
            Ok(())
        }
    }

    let (mut world, target) = assembled_mock_world(FrameTargetKind::Test);
    let out_of_range = Arc::new(Mutex::new(None));
    let by_index = Arc::new(Mutex::new(None));
    let by_entity = Arc::new(Mutex::new(None));
    install_render_pipeline_host(
        &mut world,
        Arc::new(AddressHelperHost {
            out_of_range: Arc::clone(&out_of_range),
            by_index: Arc::clone(&by_index),
            by_entity: Arc::clone(&by_entity),
        }),
    );

    render_pipeline_system(&mut world);

    assert_eq!(target.render_failure(), None);
    assert_eq!(*out_of_range.lock().unwrap(), Some(None));
    assert_eq!(*by_index.lock().unwrap(), Some(Some(true)));
    assert_eq!(*by_entity.lock().unwrap(), Some(Some(true)));
    assert_eq!(rendered_entity_ids(&world), [Some(30), Some(10)]);
}

#[test]
fn diagnostics_store_is_bounded() {
    let mut diagnostics = RenderPipelineDiagnostics::default();
    for i in 0..100 {
        diagnostics.record(RenderPipelineOverrideDiagnostic {
            error: RenderPipelineOverrideError::ExecutionAborted {
                detail: format!("err-{i}"),
            },
            fell_back_to_default: true,
        });
    }
    assert_eq!(diagnostics.entries().len(), 64);
    assert!(diagnostics.entries()[0].to_string().contains("err-36"));
    assert!(diagnostics.entries()[63].to_string().contains("err-99"));
}

#[test]
fn render_pipeline_system_emits_frame_and_camera_lifecycle_events_in_order() {
    use crate::{RenderPipelineEventKind, RenderPipelineEvents};

    let (mut world, target) = assembled_mock_world(FrameTargetKind::Test);
    let events = RenderPipelineEvents::default();
    let log = Arc::new(Mutex::new(Vec::<(RenderPipelineEventKind, Option<u32>)>::new()));

    for kind in [
        RenderPipelineEventKind::BeginFrameRendering,
        RenderPipelineEventKind::EndFrameRendering,
        RenderPipelineEventKind::BeginCameraRendering,
        RenderPipelineEventKind::EndCameraRendering,
    ] {
        let log_clone = Arc::clone(&log);
        let _ = events.subscribe(kind, move |event| {
            log_clone
                .lock()
                .unwrap()
                .push((event.kind(), event.camera().and_then(|c| c.entity()).map(Entity::index)));
        });
    }
    world.insert_resource(events);

    render_pipeline_system(&mut world);

    assert_eq!(target.render_failure(), None);
    assert_eq!(
        *log.lock().unwrap(),
        vec![
            (RenderPipelineEventKind::BeginFrameRendering, None),
            (RenderPipelineEventKind::BeginCameraRendering, Some(10)),
            (RenderPipelineEventKind::EndCameraRendering, Some(10)),
            (RenderPipelineEventKind::BeginCameraRendering, Some(20)),
            (RenderPipelineEventKind::EndCameraRendering, Some(20)),
            (RenderPipelineEventKind::BeginCameraRendering, Some(30)),
            (RenderPipelineEventKind::EndCameraRendering, Some(30)),
            (RenderPipelineEventKind::EndFrameRendering, None),
        ]
    );
}

#[test]
fn custom_pipeline_culls_world_through_frame() {
    use crate::CullingParams;

    fn mock_culler(_: &World, params: &CullingParams) -> Vec<Entity> {
        let mut out = Vec::new();
        if params.culling_mask().value() & 0b01 != 0 {
            out.push(Entity::new(101, 1));
        }
        if params.culling_mask().value() & 0b10 != 0 {
            out.push(Entity::new(202, 1));
        }
        out
    }

    struct CullingPipeline {
        observed: Arc<Mutex<Vec<Entity>>>,
    }

    impl AcaciaRenderPipeline for CullingPipeline {
        fn render(&mut self, frame: &mut AcaciaRenderPipelineFrame<'_>) {
            let results = frame.cull(
                CullingParams::new(Matrix4x4::IDENTITY, Matrix4x4::IDENTITY)
                    .with_culling_mask(RenderLayerMask::new(0b01))
                    .with_kind(CameraSourceKind::Camera3D),
            );
            *self.observed.lock().unwrap() = results.visible_entities().to_vec();
            frame.render_cameras();
        }
    }

    let (mut world, target) = assembled_mock_world(FrameTargetKind::Test);
    world
        .resource_mut::<CameraRenderers>()
        .register_kind_culler(CameraSourceKind::Camera3D, mock_culler);
    let observed = Arc::new(Mutex::new(Vec::new()));
    install_render_pipeline(
        &mut world,
        CullingPipeline {
            observed: Arc::clone(&observed),
        },
    );

    render_pipeline_system(&mut world);

    assert_eq!(target.render_failure(), None);
    assert_eq!(*observed.lock().unwrap(), vec![Entity::new(101, 1)]);
}
