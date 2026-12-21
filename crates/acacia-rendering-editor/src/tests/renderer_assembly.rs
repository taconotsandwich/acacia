//! A World View assembles a project's camera renderers as its player does.

use acacia_app::App;
use acacia_editor_host::world_view::WorldViewConfiguration;
use acacia_render::config::{RenderFeatureConstructorRegistry, RenderFeatureDescriptor};
use acacia_render::{AcaciaImmediateOverlayFeature, AcaciaRenderer, CameraRenderers, CameraSourceKind};

use crate::world_view_factory::CompiledRenderers;

const OVERLAY: &str = "acacia::immediate_overlay";

/// An app whose plugins built a live renderer with the immediate overlay and
/// registered its constructor.
fn plugin_app() -> App {
    let mut app = App::new();
    let mut live = AcaciaRenderer::new();
    live.add_feature(Box::new(AcaciaImmediateOverlayFeature));
    app.world.insert_resource(live);
    RenderFeatureConstructorRegistry::ensure_in(&mut app.world).register(
        RenderFeatureDescriptor::from_feature(&AcaciaImmediateOverlayFeature, "AcaciaImmediateOverlayFeatureAsset"),
        |_| Ok(Box::new(AcaciaImmediateOverlayFeature)),
    );
    app
}

fn features(pipeline: &AcaciaRenderer) -> Vec<(&'static str, bool)> {
    pipeline
        .feature_info()
        .into_iter()
        .map(|feature| (feature.id, feature.enabled))
        .collect()
}

fn renderer(name: &str, overlay: bool) -> acacia_loader::BakedRenderer {
    let config = acacia_render::config::AcaciaRendererConfig {
        asset_type: Some("AcaciaRenderer3DAsset".into()),
        rendering_path: None,
        settings: Default::default(),
        features: vec![acacia_render::AcaciaRenderFeatureConfig {
            id: OVERLAY.to_owned(),
            enabled: overlay,
            settings: acacia_binary::Table::new(),
            event: None,
            order: None,
        }],
        drawn_pass_tags: Vec::new(),
    };
    acacia_loader::BakedRenderer {
        id: acacia_core::AssetId::from_stable_name(name),
        pipeline: config.to_binary().unwrap(),
    }
}

/// The live renderer, the Camera3D default and each baked renderer of `world`.
fn assembled(world: &acacia_ecs::World, manifest: &acacia_loader::RendererManifest) -> String {
    let renderers = world.resource::<CameraRenderers>();
    let baked: Vec<_> = manifest
        .renderers
        .iter()
        .map(|renderer| renderers.renderer(renderer.id).map(features))
        .collect();
    format!(
        "{:?} {:?} {baked:?}",
        features(&world.resource::<AcaciaRenderer>()),
        renderers.resolve(None, Some(CameraSourceKind::Camera3D)),
    )
}

#[test]
fn the_world_view_and_the_player_assemble_the_same_renderers_from_one_manifest() {
    let mut editor = plugin_app();
    let mut player = plugin_app();
    let default = renderer("parity-default", false);
    let other = renderer("parity-other", true);
    let manifest = acacia_loader::RendererManifest {
        renderers: vec![default.clone(), other],
        defaults: vec![default.id],
        quality_levels: Vec::new(),
    };

    CompiledRenderers(manifest.clone())
        .apply(&mut editor.world)
        .expect("the World View assembles its renderers");
    acacia_runtime::PlayerComposition::new(Vec::new(), manifest.clone(), acacia_runtime::PlayerOutput::Window)
        .apply_renderers(&mut player)
        .expect("the player assembles its renderers");

    let composed = assembled(&editor.world, &manifest);
    assert_eq!(composed, assembled(&player.world, &manifest));
    assert_eq!(
        composed,
        format!(
            "[(\"{OVERLAY}\", false)] ProjectDefault({:?}) [None, Some([(\"{OVERLAY}\", true)])]",
            default.id
        )
    );
}

#[test]
fn editor_viewport_app_installs_fallback_override_policy_and_diagnostics() {
    let app = crate::viewport_world::build_editor_viewport_app_with_gpu(None);
    assert_eq!(
        app.world
            .get_resource::<acacia_render::RenderPipelineOverridePolicy>()
            .map(|policy| *policy),
        Some(acacia_render::RenderPipelineOverridePolicy::FallbackToDefault),
    );
    let diagnostics = app
        .world
        .get_resource::<acacia_render::RenderPipelineDiagnostics>()
        .expect("editor viewport app must install RenderPipelineDiagnostics");
    assert!(diagnostics.is_empty());
}
