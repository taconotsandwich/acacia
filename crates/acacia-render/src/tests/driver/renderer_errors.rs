//! Resolution and logging when a camera names a bad renderer asset.

use acacia_binary::Table;
use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, AssetReferenceResolution, Entity};
use acacia_loader::{BakedQualityLevel, BakedRenderer, RendererManifest};
use tracing::Level;

use super::*;
use crate::config::{
    AcaciaRenderFeatureConfig, AcaciaRendererConfig, RenderFeatureConstructorRegistry, RenderFeatureDescriptor,
    assemble_renderers, renderer_feature_info,
};
use crate::script_feature::CurrentScriptRenderCamera;
use crate::test_logs::logged;
use crate::{AcaciaRenderFeature, RenderPassEvent};

struct NamedPassFeature {
    id: &'static str,
}

impl AcaciaRenderFeature for NamedPassFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.add_pass(self.id, |_| {});
        });
    }
}

impl crate::engine::NativeRenderFeature for NamedPassFeature {}

fn feature_registry() -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    for id in ["default_3d", "alt_3d", "default_2d", "alt_2d"] {
        let mut descriptor = RenderFeatureDescriptor::new(id, id);
        if id.ends_with("_2d") {
            descriptor = descriptor.with_kinds(&[CameraSourceKind::Camera2D]);
        }
        registry.register(descriptor, move |_kind| Ok(Box::new(NamedPassFeature { id })));
    }
    registry
}

fn bake_renderer(name: &str, asset_type: &str, feature: &str) -> BakedRenderer {
    let config = AcaciaRendererConfig {
        asset_type: Some(asset_type.to_string()),
        rendering_path: None,
        settings: Table::new(),
        features: vec![AcaciaRenderFeatureConfig {
            id: feature.to_string(),
            enabled: true,
            settings: Table::new(),
            event: None,
            order: None,
        }],
        drawn_pass_tags: Vec::new(),
    };
    BakedRenderer {
        id: AssetId::from_stable_name(name),
        pipeline: config.to_binary().expect("config encodes"),
    }
}

struct AssembledFixtures {
    world: World,
    default_3d: AssetId,
    alt_3d: AssetId,
    default_2d: AssetId,
    alt_2d: AssetId,
}

fn assembled_world(quality_levels: Vec<BakedQualityLevel>) -> AssembledFixtures {
    let default_3d = bake_renderer("test.default_3d", "acacia.render.renderer3d", "default_3d");
    let alt_3d = bake_renderer("test.alt_3d", "acacia.render.renderer3d", "alt_3d");
    let default_2d = bake_renderer("test.default_2d", "acacia.render.renderer2d", "default_2d");
    let alt_2d = bake_renderer("test.alt_2d", "acacia.render.renderer2d", "alt_2d");

    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(feature_registry());
    let mut renderers = CameraRenderers::default();
    let mut chain_2d = AcaciaRenderer::new();
    chain_2d.add_feature(Box::new(NamedPassFeature { id: "default_2d" }));
    renderers.insert_kind(CameraSourceKind::Camera2D, chain_2d);
    world.insert_resource(renderers);

    let manifest = RendererManifest {
        renderers: vec![default_3d.clone(), alt_3d.clone(), default_2d.clone(), alt_2d.clone()],
        defaults: vec![default_3d.id, default_2d.id],
        quality_levels,
    };
    assemble_renderers(&mut world, &manifest).expect("assembly succeeds");

    AssembledFixtures {
        world,
        default_3d: default_3d.id,
        alt_3d: alt_3d.id,
        default_2d: default_2d.id,
        alt_2d: alt_2d.id,
    }
}

fn render_once(world: &mut World, output: RenderOutputDescriptor) -> Option<String> {
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(world, &mut graph, &target, &settings);
    frame.render_output(world, output);
    frame.graph.pass(0).map(|pass| pass.name.clone())
}

fn logged_renderer_errors(f: impl FnOnce()) -> Vec<String> {
    logged(Level::ERROR, f)
        .into_iter()
        .filter(|message| !message.starts_with("render graph execution failed:"))
        .collect()
}

#[test]
fn wrong_kind_renderer_for_3d_falls_back_to_3d_default_and_logs_once() {
    let mut fx = assembled_world(Vec::new());
    let camera = Entity::new(11, 2);
    let output = RenderOutputDescriptor::new(Some(camera), None)
        .with_kind(Some(CameraSourceKind::Camera3D))
        .with_renderer(Some(fx.alt_2d));

    assert_eq!(
        fx.world
            .resource::<CameraRenderers>()
            .resolve(Some(fx.alt_2d), Some(CameraSourceKind::Camera3D)),
        AssetReferenceResolution::ProjectDefault(fx.default_3d)
    );
    assert!(
        renderer_feature_info(&fx.world, CameraSourceKind::Camera3D, Some(fx.alt_2d)).is_none(),
        "runtime renderer queries refuse a 2D renderer for Camera3D"
    );

    let errors = logged_renderer_errors(|| {
        let first = render_once(&mut fx.world, output.clone());
        assert_eq!(first.as_deref(), Some("default_3d"));
        let script_cam = fx.world.resource::<CurrentScriptRenderCamera>().0.clone();
        assert_eq!(
            script_cam.renderer().map(|renderer| renderer.id()),
            Some(fx.default_3d),
            "script features see the resolved default renderer, not the raw 2D id"
        );
        // Second frame with the same camera and bad id logs nothing more.
        let second = render_once(&mut fx.world, output.clone());
        assert_eq!(second.as_deref(), Some("default_3d"));
    });

    assert_eq!(errors.len(), 1, "expected one error across repeated frames: {errors:?}");
    let msg = &errors[0];
    assert!(msg.contains(&format!("{camera:?}")), "missing camera entity in: {msg}");
    assert!(msg.contains(&fx.alt_2d.to_string()), "missing renderer id in: {msg}");
    assert!(
        msg.contains("Camera2D") && msg.contains("Camera3D"),
        "missing wrong-kind reason in: {msg}"
    );
}

#[test]
fn wrong_kind_renderer_for_2d_falls_back_to_2d_default_and_logs_once() {
    let mut fx = assembled_world(Vec::new());
    let camera = Entity::new(22, 1);
    let output = RenderOutputDescriptor::new(Some(camera), None)
        .with_kind(Some(CameraSourceKind::Camera2D))
        .with_renderer(Some(fx.alt_3d));

    assert_eq!(
        fx.world
            .resource::<CameraRenderers>()
            .resolve(Some(fx.alt_3d), Some(CameraSourceKind::Camera2D)),
        AssetReferenceResolution::ProjectDefault(fx.default_2d)
    );
    assert!(
        renderer_feature_info(&fx.world, CameraSourceKind::Camera2D, Some(fx.alt_3d)).is_none(),
        "runtime renderer queries refuse a 3D renderer for Camera2D"
    );

    let errors = logged_renderer_errors(|| {
        assert_eq!(
            render_once(&mut fx.world, output.clone()).as_deref(),
            Some("default_2d")
        );
        let script_cam = fx.world.resource::<CurrentScriptRenderCamera>().0.clone();
        assert_eq!(script_cam.renderer().map(|renderer| renderer.id()), Some(fx.default_2d));
        assert_eq!(
            render_once(&mut fx.world, output.clone()).as_deref(),
            Some("default_2d")
        );
    });

    assert_eq!(errors.len(), 1, "expected one error across repeated frames: {errors:?}");
    let msg = &errors[0];
    assert!(msg.contains(&format!("{camera:?}")), "missing camera entity in: {msg}");
    assert!(msg.contains(&fx.alt_3d.to_string()), "missing renderer id in: {msg}");
    assert!(
        msg.contains("Camera3D") && msg.contains("Camera2D"),
        "missing wrong-kind reason in: {msg}"
    );
}

#[test]
fn unknown_renderer_logs_once_relogs_on_change_or_recovery_and_stays_silent_for_good_or_none() {
    let mut fx = assembled_world(Vec::new());
    let camera = Entity::new(33, 4);
    let unknown_a = AssetId::from_stable_name("test.unknown_a");
    let unknown_b = AssetId::from_stable_name("test.unknown_b");

    let make = |renderer| {
        RenderOutputDescriptor::new(Some(camera), None)
            .with_kind(Some(CameraSourceKind::Camera3D))
            .with_renderer(renderer)
    };

    // Valid renderer and None log nothing.
    let quiet = logged_renderer_errors(|| {
        assert_eq!(render_once(&mut fx.world, make(None)).as_deref(), Some("default_3d"));
        assert_eq!(
            render_once(&mut fx.world, make(Some(AssetId::NIL))).as_deref(),
            Some("default_3d")
        );
        assert_eq!(
            render_once(&mut fx.world, make(Some(fx.alt_3d))).as_deref(),
            Some("alt_3d")
        );
        assert_eq!(
            render_once(&mut fx.world, make(Some(fx.default_3d))).as_deref(),
            Some("default_3d")
        );
    });
    assert!(quiet.is_empty(), "valid and default renderers must not log: {quiet:?}");

    // First unknown id logs once across two frames.
    let first = logged_renderer_errors(|| {
        assert_eq!(
            render_once(&mut fx.world, make(Some(unknown_a))).as_deref(),
            Some("default_3d")
        );
        assert_eq!(
            render_once(&mut fx.world, make(Some(unknown_a))).as_deref(),
            Some("default_3d")
        );
    });
    assert_eq!(first.len(), 1, "expected one log for unknown_a: {first:?}");
    assert!(first[0].contains(&format!("{camera:?}")));
    assert!(first[0].contains(&unknown_a.to_string()));
    assert!(first[0].contains("unknown"));

    // Switching to another bad id logs again.
    let second = logged_renderer_errors(|| {
        assert_eq!(
            render_once(&mut fx.world, make(Some(unknown_b))).as_deref(),
            Some("default_3d")
        );
    });
    assert_eq!(second.len(), 1, "switching bad id must log again: {second:?}");
    assert!(second[0].contains(&unknown_b.to_string()));

    // Switching to a good renderer clears the recorded error so the same bad id logs again later.
    let recovery = logged_renderer_errors(|| {
        assert_eq!(
            render_once(&mut fx.world, make(Some(fx.alt_3d))).as_deref(),
            Some("alt_3d")
        );
    });
    assert!(recovery.is_empty());

    let repeat = logged_renderer_errors(|| {
        assert_eq!(
            render_once(&mut fx.world, make(Some(unknown_b))).as_deref(),
            Some("default_3d")
        );
    });
    assert_eq!(
        repeat.len(),
        1,
        "re-entering the same bad id after a good one must log again: {repeat:?}"
    );
}

#[test]
fn renderer_absent_in_active_quality_level_names_the_quality_level() {
    let missing_substitute = AssetId::from_stable_name("test.missing_substitute");
    let alt_3d_id = AssetId::from_stable_name("test.alt_3d");
    let mut fx = assembled_world(vec![BakedQualityLevel {
        defaults: Vec::new(),
        substitutions: vec![(alt_3d_id, missing_substitute)],
    }]);
    let camera = Entity::new(44, 1);
    let output = RenderOutputDescriptor::new(Some(camera), None)
        .with_kind(Some(CameraSourceKind::Camera3D))
        .with_renderer(Some(fx.alt_3d));

    let errors = logged_renderer_errors(|| {
        assert_eq!(render_once(&mut fx.world, output).as_deref(), Some("default_3d"));
    });
    assert_eq!(errors.len(), 1, "expected one quality-level error: {errors:?}");
    assert!(errors[0].contains(&format!("{camera:?}")));
    assert!(errors[0].contains(&fx.alt_3d.to_string()));
    assert!(
        errors[0].contains("quality level 0"),
        "expected active quality level reason: {}",
        errors[0]
    );
}

#[test]
fn unassembled_world_logs_nothing_for_unknown_renderer() {
    let mut world = World::new();
    world.insert_resource(pipeline_of("live"));
    world.insert_resource(CameraRenderers::default());
    let unknown = AssetId::from_stable_name("test.pre_assembly_unknown");
    let output = RenderOutputDescriptor::new(Some(Entity::new(55, 1)), None)
        .with_kind(Some(CameraSourceKind::Camera3D))
        .with_renderer(Some(unknown));

    let errors = logged_renderer_errors(|| {
        assert_eq!(render_once(&mut world, output).as_deref(), Some("live"));
    });
    assert!(
        errors.is_empty(),
        "nothing may be logged before renderers are assembled: {errors:?}"
    );
}

#[test]
fn pipeline_frame_and_frame_preparers_receive_resolved_renderer() {
    #[derive(Default)]
    struct SeenOutputs(Vec<Option<AssetId>>);
    impl Resource for SeenOutputs {}

    struct PlannedCamera(Entity, AssetId);
    impl Resource for PlannedCamera {}

    fn planned_camera_outputs(world: &World) -> Vec<(i32, RenderOutputDescriptor)> {
        let cam = world.resource::<PlannedCamera>();
        vec![(
            0,
            RenderOutputDescriptor::new(Some(cam.0), None)
                .with_kind(Some(CameraSourceKind::Camera3D))
                .with_renderer(Some(cam.1)),
        )]
    }

    fn capture_outputs(
        world: &mut World,
        outputs: &[RenderOutputDescriptor],
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        world.resource_mut::<SeenOutputs>().0 = outputs.iter().map(RenderOutputDescriptor::renderer).collect();
        Ok(())
    }

    let mut fx = assembled_world(Vec::new());
    fx.world.insert_resource(SeenOutputs::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register_frame(capture_outputs);
    fx.world.insert_resource(preparers);

    let bad_2d = fx.alt_2d;
    let camera = Entity::new(66, 1);
    fx.world.insert_resource(PlannedCamera(camera, bad_2d));
    fx.world.resource_mut::<CameraRenderers>().register_kind_cameras(
        CameraSourceKind::Camera3D,
        KindCameras::new(planned_camera_outputs, |world, frame, output| {
            frame.render_output(world, output);
        }),
    );

    let planned = crate::driver::cameras::prepare_frame(&mut fx.world).expect("prepare_frame succeeds");
    assert_eq!(
        fx.world.resource::<SeenOutputs>().0,
        vec![Some(fx.default_3d)],
        "frame preparers must see the resolved renderer, not the bad 2D id"
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let engine_frame = RenderFrame::begin(&mut fx.world, &mut graph, &target, &settings);
    let pipeline_frame = AcaciaRenderPipelineFrame::new(&mut fx.world, engine_frame, planned);
    assert_eq!(pipeline_frame.cameras().len(), 1);
    assert_eq!(
        pipeline_frame.cameras()[0].renderer().map(|renderer| renderer.id()),
        Some(fx.default_3d),
        "AcaciaRenderPipelineFrame::cameras() must expose the resolved renderer"
    );
}

#[test]
fn despawned_cameras_are_pruned_from_reported_bad_renderers_at_frame_end() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::RenderCorePlugin);
    app.world.insert_resource(AcaciaRenderer::new());
    app.world.insert_resource(feature_registry());
    let mut renderers = CameraRenderers::default();
    let mut chain_2d = AcaciaRenderer::new();
    chain_2d.add_feature(Box::new(NamedPassFeature { id: "default_2d" }));
    renderers.insert_kind(CameraSourceKind::Camera2D, chain_2d);
    app.world.insert_resource(renderers);

    let default_3d = bake_renderer("test.prune.default_3d", "acacia.render.renderer3d", "default_3d");
    let default_2d = bake_renderer("test.prune.default_2d", "acacia.render.renderer2d", "default_2d");
    let manifest = RendererManifest {
        renderers: vec![default_3d.clone(), default_2d.clone()],
        defaults: vec![default_3d.id, default_2d.id],
        quality_levels: Vec::new(),
    };
    assemble_renderers(&mut app.world, &manifest).expect("assembly succeeds");

    let cam_gone = app.world.spawn();
    let cam_live = app.world.spawn();
    let unknown = AssetId::from_stable_name("test.prune.unknown");
    let make = |camera| {
        RenderOutputDescriptor::new(Some(camera), None)
            .with_kind(Some(CameraSourceKind::Camera3D))
            .with_renderer(Some(unknown))
    };

    let errors = logged_renderer_errors(|| {
        render_once(&mut app.world, make(cam_gone));
        render_once(&mut app.world, make(cam_live));
    });
    assert_eq!(errors.len(), 2, "each camera logs once: {errors:?}");
    assert_eq!(app.world.resource::<CameraRenderers>().reported_bad_renderers.len(), 2);

    // Despawn one camera and end the frame; only the live camera stays recorded.
    assert!(app.world.despawn(cam_gone));
    app.update();

    {
        let renderers = app.world.resource::<CameraRenderers>();
        let recorded = &renderers.reported_bad_renderers;
        assert!(
            !recorded.contains_key(&Some(cam_gone)),
            "despawned camera entry must be pruned at frame end"
        );
        assert!(
            recorded.contains_key(&Some(cam_live)),
            "live camera entry must stay recorded across frames"
        );
        assert_eq!(recorded.len(), 1);
    }

    // Live camera still does not re-log on the following frame.
    let next_errors = logged_renderer_errors(|| {
        render_once(&mut app.world, make(cam_live));
    });
    assert!(
        next_errors.is_empty(),
        "live camera must not re-log after another camera is pruned: {next_errors:?}"
    );
}
