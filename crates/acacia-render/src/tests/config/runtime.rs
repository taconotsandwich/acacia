use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use acacia_binary::{Table, Value};
use acacia_core::{AssetId, SettingBlock, SettingSchema};
use acacia_ecs::World;
use acacia_loader::{BakedQualityLevel, BakedRenderer, RendererManifest};

use crate::config::settings::{f32_field, setting_f32};
use crate::config::{
    AcaciaRenderFeatureConfig, AcaciaRendererConfig, FeatureSettingError, RenderConfigError,
    RenderFeatureConstructorRegistry, RenderFeatureDescriptor, assemble_renderers, insert_renderer_feature,
    move_renderer_feature, remove_renderer_feature, renderer_feature_count, renderer_feature_info,
    renderer_setting_schema, set_renderer_feature_enabled, set_renderer_feature_setting,
};
use crate::{AcaciaRenderFeature, AcaciaRenderer, CameraRenderers, CameraSourceKind, RenderPassEvent};

const BASE_ID: &str = "test::base";
const EXTRA_ID: &str = "test::extra";
const ALT_ID: &str = "test::alt";

#[derive(Default)]
struct GainState(AtomicU32);

struct ConfigurableFeature {
    id: &'static str,
    event: RenderPassEvent,
    order: i32,
    gain: f32,
    applied: Arc<GainState>,
}

impl ConfigurableFeature {
    fn new(id: &'static str, event: RenderPassEvent, order: i32, applied: Arc<GainState>) -> Self {
        Self {
            id,
            event,
            order,
            gain: 1.0,
            applied,
        }
    }

    fn schema(id: &str) -> SettingSchema {
        SettingSchema {
            type_name: id.to_owned(),
            fields: vec![
                f32_field("gain", 1.0, Some(0.0), Some(4.0)),
                f32_field("bias", 0.0, Some(-1.0), Some(1.0)),
            ],
        }
    }
}

impl AcaciaRenderFeature for ConfigurableFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(self.event)
    }

    fn order(&self) -> i32 {
        self.order
    }

    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for ConfigurableFeature {
    fn settings_schema(&self) -> SettingSchema {
        Self::schema(self.id)
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.gain = setting_f32(settings, "gain")?;
        self.applied.0.store(self.gain.to_bits(), Ordering::SeqCst);
        Ok(())
    }
}

fn renderer_bytes(kind: CameraSourceKind, features: Vec<AcaciaRenderFeatureConfig>) -> Vec<u8> {
    let asset_type = match kind {
        CameraSourceKind::Camera2D => "acacia.render.renderer2d",
        _ => "acacia.render.renderer3d",
    };
    AcaciaRendererConfig {
        asset_type: Some(asset_type.to_owned()),
        rendering_path: None,
        settings: Table::new(),
        features,
        drawn_pass_tags: Vec::new(),
    }
    .to_binary()
    .unwrap()
}

fn feature_config(id: &str, enabled: bool, settings: Table) -> AcaciaRenderFeatureConfig {
    AcaciaRenderFeatureConfig {
        id: id.to_owned(),
        enabled,
        settings,
        event: None,
        order: None,
    }
}

fn setup_world() -> (World, RendererManifest, AssetId, AssetId, Arc<GainState>) {
    let base_gain = Arc::new(GainState::default());
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());

    let mut registry = RenderFeatureConstructorRegistry::new();
    let gain_for_base = Arc::clone(&base_gain);
    registry.register(
        RenderFeatureDescriptor::new(BASE_ID, "BaseAsset")
            .with_settings(ConfigurableFeature::schema(BASE_ID))
            .with_event(RenderPassEvent::Opaques)
            .with_order(0),
        move |_| {
            Ok(Box::new(ConfigurableFeature::new(
                BASE_ID,
                RenderPassEvent::Opaques,
                0,
                Arc::clone(&gain_for_base),
            )))
        },
    );
    registry.register(
        RenderFeatureDescriptor::new(EXTRA_ID, "ExtraAsset")
            .with_settings(ConfigurableFeature::schema(EXTRA_ID))
            .with_event(RenderPassEvent::PostProcessing)
            .with_order(100),
        |_| {
            Ok(Box::new(ConfigurableFeature::new(
                EXTRA_ID,
                RenderPassEvent::PostProcessing,
                100,
                Arc::new(GainState::default()),
            )))
        },
    );
    registry.register(
        RenderFeatureDescriptor::new(ALT_ID, "AltAsset")
            .with_settings(ConfigurableFeature::schema(ALT_ID))
            .with_event(RenderPassEvent::AfterRendering)
            .with_order(200),
        |_| {
            Ok(Box::new(ConfigurableFeature::new(
                ALT_ID,
                RenderPassEvent::AfterRendering,
                200,
                Arc::new(GainState::default()),
            )))
        },
    );
    registry.register_renderer_settings(
        CameraSourceKind::Camera3D,
        SettingSchema {
            type_name: "acacia.render.renderer3d".to_owned(),
            fields: vec![f32_field("exposure_bias", 0.0, Some(-8.0), Some(8.0))],
        },
    );
    world.insert_resource(registry);

    let default_id = AssetId::from_stable_name("runtime.default3d");
    let named_id = AssetId::from_stable_name("runtime.named3d");
    let mut base_settings = Table::new();
    base_settings.insert("gain".to_owned(), Value::Float(2.0));
    let manifest = RendererManifest {
        defaults: vec![default_id],
        renderers: vec![
            BakedRenderer {
                id: default_id,
                pipeline: renderer_bytes(
                    CameraSourceKind::Camera3D,
                    vec![feature_config(BASE_ID, true, base_settings.clone())],
                ),
            },
            BakedRenderer {
                id: named_id,
                pipeline: renderer_bytes(
                    CameraSourceKind::Camera3D,
                    vec![feature_config(BASE_ID, true, base_settings)],
                ),
            },
        ],
        quality_levels: vec![
            BakedQualityLevel::default(),
            BakedQualityLevel {
                defaults: vec![default_id],
                ..BakedQualityLevel::default()
            },
        ],
    };
    assemble_renderers(&mut world, &manifest).unwrap();
    (world, manifest, default_id, named_id, base_gain)
}

#[test]
fn runtime_overrides_target_kind_and_renderer_and_survive_reassembly() {
    let (mut world, manifest, default_id, named_id, base_gain) = setup_world();

    assert_eq!(renderer_feature_count(&world, CameraSourceKind::Camera3D, None), 1);
    assert_eq!(
        renderer_feature_count(&world, CameraSourceKind::Camera3D, Some(AssetId::NIL)),
        1
    );
    assert_eq!(
        renderer_feature_count(&world, CameraSourceKind::Camera3D, Some(named_id)),
        1
    );
    assert_eq!(renderer_feature_count(&world, CameraSourceKind::Camera2D, None), 0);

    // Edit named renderer only; default renderer stays unchanged.
    insert_renderer_feature(
        &mut world,
        CameraSourceKind::Camera3D,
        Some(named_id),
        EXTRA_ID,
        true,
        None,
        None,
        &Table::new(),
    )
    .unwrap();
    assert_eq!(renderer_feature_count(&world, CameraSourceKind::Camera3D, None), 1);
    assert_eq!(
        renderer_feature_count(&world, CameraSourceKind::Camera3D, Some(named_id)),
        2
    );

    // Default renderer edits: enable toggle, setting edit preserving prior keys, insert, move, remove.
    set_renderer_feature_enabled(&mut world, CameraSourceKind::Camera3D, None, BASE_ID, false).unwrap();
    set_renderer_feature_setting(
        &mut world,
        CameraSourceKind::Camera3D,
        Some(AssetId::NIL),
        BASE_ID,
        "bias",
        Value::Float(0.5),
    )
    .unwrap();
    assert_eq!(
        f32::from_bits(base_gain.0.load(Ordering::SeqCst)),
        2.0,
        "setting another key preserves the assembled gain"
    );

    insert_renderer_feature(
        &mut world,
        CameraSourceKind::Camera3D,
        Some(default_id),
        ALT_ID,
        true,
        None,
        None,
        &Table::new(),
    )
    .unwrap();
    move_renderer_feature(
        &mut world,
        CameraSourceKind::Camera3D,
        None,
        ALT_ID,
        Some(RenderPassEvent::BeforeRendering),
        0,
    )
    .unwrap();
    let before = renderer_feature_info(&world, CameraSourceKind::Camera3D, None).unwrap();
    assert_eq!(before.iter().map(|info| info.id).collect::<Vec<_>>(), [ALT_ID, BASE_ID]);
    assert!(!before[1].enabled);

    // Post-assembly edit survives reassembly and replaces by key.
    world.resource_mut::<CameraRenderers>().record_kind_post_assembly(
        CameraSourceKind::Camera3D,
        "marker",
        |pipeline| {
            let _ = pipeline.set_feature_enabled(ALT_ID, false);
        },
    );

    // Re-assemble and switch quality level.
    assemble_renderers(&mut world, &manifest).unwrap();
    world
        .resource_mut::<CameraRenderers>()
        .set_quality_level(Some(1))
        .unwrap();
    assemble_renderers(&mut world, &manifest).unwrap();

    let after = renderer_feature_info(&world, CameraSourceKind::Camera3D, None).unwrap();
    assert_eq!(after.iter().map(|info| info.id).collect::<Vec<_>>(), [ALT_ID, BASE_ID]);
    assert!(!after[1].enabled);

    let named_after = renderer_feature_info(&world, CameraSourceKind::Camera3D, Some(named_id)).unwrap();
    assert_eq!(
        named_after.iter().map(|info| info.id).collect::<Vec<_>>(),
        [BASE_ID, EXTRA_ID]
    );

    remove_renderer_feature(&mut world, CameraSourceKind::Camera3D, Some(named_id), EXTRA_ID).unwrap();
    assert_eq!(
        renderer_feature_count(&world, CameraSourceKind::Camera3D, Some(named_id)),
        1
    );
    assemble_renderers(&mut world, &manifest).unwrap();
    assert_eq!(
        renderer_feature_count(&world, CameraSourceKind::Camera3D, Some(named_id)),
        1
    );
}

#[test]
fn invalid_runtime_edits_fail_without_mutating_the_live_renderer() {
    let (mut world, _, _, named_id, _) = setup_world();

    let missing_feature =
        set_renderer_feature_enabled(&mut world, CameraSourceKind::Camera3D, None, "test::missing", false);
    assert!(matches!(
        missing_feature,
        Err(RenderConfigError::FeatureNotFound { .. })
    ));

    let unknown_key = set_renderer_feature_setting(
        &mut world,
        CameraSourceKind::Camera3D,
        None,
        BASE_ID,
        "nonexistent",
        Value::Float(1.0),
    );
    assert!(matches!(
        unknown_key,
        Err(RenderConfigError::InvalidFeatureSettings { .. })
    ));

    let bad_value = set_renderer_feature_setting(
        &mut world,
        CameraSourceKind::Camera3D,
        None,
        BASE_ID,
        "gain",
        Value::Float(99.0),
    );
    assert!(matches!(
        bad_value,
        Err(RenderConfigError::InvalidFeatureSettings { .. })
    ));

    let wrong_kind = set_renderer_feature_enabled(&mut world, CameraSourceKind::Camera2D, None, BASE_ID, false);
    assert!(matches!(wrong_kind, Err(RenderConfigError::RendererNotFound { .. })));

    let missing_renderer = set_renderer_feature_enabled(
        &mut world,
        CameraSourceKind::Camera3D,
        Some(AssetId::from_stable_name("runtime.unknown")),
        BASE_ID,
        false,
    );
    assert!(matches!(
        missing_renderer,
        Err(RenderConfigError::RendererNotFound { .. })
    ));

    // Verify live renderer and named renderer remain intact.
    let info = renderer_feature_info(&world, CameraSourceKind::Camera3D, None).unwrap();
    assert_eq!(info.len(), 1);
    assert!(info[0].enabled);
    assert!(world.resource_mut::<CameraRenderers>().renderer_mut(named_id).is_some());
}

#[test]
fn setting_schema_returns_feature_and_renderer_schemas() {
    let (world, _, _, _, _) = setup_world();

    let feature_schema = renderer_setting_schema(&world, CameraSourceKind::Camera3D, None, Some(BASE_ID)).unwrap();
    assert_eq!(feature_schema.type_name, BASE_ID);
    assert_eq!(feature_schema.fields.len(), 2);

    let renderer_schema = renderer_setting_schema(&world, CameraSourceKind::Camera3D, None, None).unwrap();
    assert_eq!(renderer_schema.type_name, "acacia.render.renderer3d");
    assert_eq!(renderer_schema.fields[0].name, "exposure_bias");
}
