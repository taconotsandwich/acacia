use super::*;
use crate::AcaciaRenderFeature;
use crate::RenderPassEvent;
use crate::config::RenderFeatureDescriptor;
use acacia_binary::{Table, Value};
use acacia_ecs::World;

/// Stub feature whose `name()` reports a caller-set tag, so tests can tell a
/// kept plugin-built instance ("baseline") from a reconstructed one
/// ("rebuilt") through `feature_info`.
struct TaggedFeature {
    id: &'static str,
    tag: &'static str,
    place: Option<(RenderPassEvent, i32)>,
}

impl AcaciaRenderFeature for TaggedFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.tag
    }
    fn event(&self) -> Option<RenderPassEvent> {
        self.place.map(|(event, _)| event)
    }
    fn order(&self) -> i32 {
        self.place.map_or(0, |(_, order)| order)
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for TaggedFeature {}

/// Where the built-in feature `id` draws, for the ones these tests stand in
/// for: the 3D chain's, the 2D-only chain's sprites into `hdr`, and the
/// screen overlay into `ldr`.
fn builtin_place(id: &str) -> Option<(RenderPassEvent, i32)> {
    Some(match id {
        "acacia::shadow" => (RenderPassEvent::Shadows, 0),
        "acacia::gbuffer" => (RenderPassEvent::GBuffer, 0),
        "acacia::ssr" => (RenderPassEvent::AfterGBuffer, 400),
        "acacia::opaque" => (RenderPassEvent::Opaques, 0),
        "acacia::sky" => (RenderPassEvent::Skybox, 0),
        "acacia::transparent" => (RenderPassEvent::Transparents, 300),
        "acacia::sprites" => (RenderPassEvent::AfterTransparents, 100),
        "acacia::temporal_anti_aliasing" => (RenderPassEvent::PostProcessing, 0),
        "acacia::bloom" => (RenderPassEvent::PostProcessing, 200),
        "acacia::tonemap" => (RenderPassEvent::PostProcessing, 500),
        "acacia::ui_world_space" => (RenderPassEvent::UI, 0),
        "acacia::ui_screen_camera" => (RenderPassEvent::UI, 100),
        "acacia::ui_overlay" => (RenderPassEvent::UI, 200),
        "acacia::anti_aliasing" => (RenderPassEvent::AfterUI, 0),
        "acacia::composite" => (RenderPassEvent::Composite, 0),
        _ => return None,
    })
}

/// A stand-in for the feature `id`, at the built-in's place if it is one.
fn tagged(id: &'static str, tag: &'static str) -> Box<TaggedFeature> {
    Box::new(TaggedFeature {
        id,
        tag,
        place: builtin_place(id),
    })
}

/// The screen overlay drawn into the graph output, over the composite.
fn frame_overlay(tag: &'static str) -> Box<TaggedFeature> {
    Box::new(TaggedFeature {
        id: "acacia::ui_overlay",
        tag,
        place: Some((RenderPassEvent::AfterRendering, 200)),
    })
}

/// The built-ins these tests stand in for.
const BUILTINS: [&str; 15] = [
    "acacia::shadow",
    "acacia::gbuffer",
    "acacia::ssr",
    "acacia::opaque",
    "acacia::sky",
    "acacia::transparent",
    "acacia::sprites",
    "acacia::temporal_anti_aliasing",
    "acacia::bloom",
    "acacia::tonemap",
    "acacia::ui_world_space",
    "acacia::ui_screen_camera",
    "acacia::ui_overlay",
    "acacia::anti_aliasing",
    "acacia::composite",
];

/// The camera kinds the built-in `id` serves: the 2D layer serves Camera2D
/// alone, the 3D scene passes Camera3D alone, and the rest both.
fn builtin_kinds(id: &str) -> &'static [CameraSourceKind] {
    match id {
        "acacia::sprites" => &[CameraSourceKind::Camera2D],
        "acacia::shadow"
        | "acacia::gbuffer"
        | "acacia::ssr"
        | "acacia::opaque"
        | "acacia::sky"
        | "acacia::transparent"
        | "acacia::temporal_anti_aliasing" => &[CameraSourceKind::Camera3D],
        _ => &[CameraSourceKind::Camera3D, CameraSourceKind::Camera2D],
    }
}

type Construct = fn(
    &'static str,
    CameraSourceKind,
) -> Result<Box<dyn crate::engine::NativeRenderFeature>, Box<dyn std::error::Error + Send + Sync>>;

/// A registry of a stand-in for each of `ids`, serving the kinds its
/// built-in serves, that `construct` builds; the temporal resolve is the
/// default the screen-space anti-aliasing replaces.
fn registry_with(ids: &[&'static str], construct: Construct) -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    for &id in ids {
        let mut descriptor = RenderFeatureDescriptor::new(id, "StandInFeatureAsset").with_kinds(builtin_kinds(id));
        if id == "acacia::temporal_anti_aliasing" {
            descriptor = descriptor.with_yields_to("acacia::anti_aliasing");
        }
        registry.register(descriptor, move |kind| construct(id, kind));
    }
    registry
}

/// The [`BUILTINS`], each constructed as a rebuilt stand-in.
fn builtins() -> RenderFeatureConstructorRegistry {
    registry_with(&BUILTINS, |id, _kind| Ok(tagged(id, "rebuilt")))
}

fn config(asset_type: &str, features: Vec<(&str, bool, Table)>) -> AcaciaRendererConfig {
    AcaciaRendererConfig {
        asset_type: Some(asset_type.to_string()),
        rendering_path: None,
        settings: Table::new(),
        features: features
            .into_iter()
            .map(|(id, enabled, settings)| crate::AcaciaRenderFeatureConfig {
                id: id.to_string(),
                enabled,
                settings,
                event: None,
                order: None,
            })
            .collect(),
        drawn_pass_tags: Vec::new(),
    }
}

fn pipeline_of(ids: &[&'static str]) -> AcaciaRenderer {
    let mut pipeline = AcaciaRenderer::new();
    for &id in ids {
        pipeline.add_feature(tagged(id, "baseline"));
    }
    pipeline
}

fn ids_of(pipeline: &AcaciaRenderer) -> Vec<&'static str> {
    pipeline.feature_info().iter().map(|f| f.id).collect()
}

#[test]
fn keep_leaves_a_present_feature_where_it_draws_without_constructing() {
    // 2D context: an authored ui_overlay with empty settings is kept, not
    // rebuilt, and stays after composite, where its event puts it.
    // build_feature must never run.
    let mut pipeline = pipeline_of(&["acacia::sprites", "acacia::composite"]);
    pipeline.add_feature(frame_overlay("baseline"));

    let config = config(
        "acacia.render.renderer2d",
        vec![("acacia::ui_overlay", true, Table::new())],
    );

    merge_pipeline_config_into(&config, &mut pipeline, &builtins()).expect("settings-less keep merges");

    let info = pipeline.feature_info();
    let ids: Vec<&str> = info.iter().map(|f| f.id).collect();
    assert_eq!(ids, vec!["acacia::sprites", "acacia::composite", "acacia::ui_overlay"]);
    let overlay = info
        .iter()
        .find(|f| f.id == "acacia::ui_overlay")
        .expect("overlay present");
    assert_eq!(overlay.name, "baseline", "kept instance must not be rebuilt");
}

#[test]
fn non_empty_settings_reconstruct_present_feature() {
    // A present feature authored with a non-empty settings table keeps
    // today's behavior: reconstructed via build_feature, replacing the
    // baseline instance in place.
    let mut pipeline = pipeline_of(&["acacia::tonemap"]);

    let mut settings = Table::new();
    settings.insert("contrast".to_string(), Value::Float(1.0));
    let config = config("acacia.render.renderer3d", vec![("acacia::tonemap", true, settings)]);
    let mut registry = builtins();
    let schema = acacia_core::SettingSchema::new(
        "acacia::tonemap".to_owned(),
        vec![crate::config::settings::f32_field("contrast", 1.0, None, None)],
    )
    .unwrap();
    registry.register(
        RenderFeatureDescriptor::new("acacia::tonemap", "StandInFeatureAsset").with_settings(schema),
        |_kind| Ok(tagged("acacia::tonemap", "rebuilt")),
    );

    merge_pipeline_config_into(&config, &mut pipeline, &registry).expect("non-empty settings merge");

    let info = pipeline.feature_info();
    let tonemap = info
        .iter()
        .find(|f| f.id == "acacia::tonemap")
        .expect("tonemap present");
    assert_eq!(
        tonemap.name, "rebuilt",
        "non-empty settings must reconstruct the feature"
    );
}

#[test]
fn empty_settings_keep_merges_without_a_registered_constructor() {
    // A plugin-only present feature with empty authored settings must merge
    // even when build_feature would reject it: the Keep path never
    // constructs, which is intentionally more permissive than reconstruct.
    let mut pipeline = pipeline_of(&["acacia::sprites", "acacia::ui_overlay"]);

    let config = config(
        "acacia.render.renderer2d",
        vec![
            ("acacia::sprites", true, Table::new()),
            ("acacia::ui_overlay", true, Table::new()),
        ],
    );

    let refusing = registry_with(&BUILTINS, |id, _kind| {
        Err(format!("no constructor registered for \"{id}\"").into())
    });
    merge_pipeline_config_into(&config, &mut pipeline, &refusing)
        .expect("empty-settings keep merges without a constructor");

    let ids: Vec<&str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(ids, vec!["acacia::sprites", "acacia::ui_overlay"]);
}

#[test]
fn renderer_3d_insert_places_anti_aliasing_after_the_ui_passes() {
    // The regression: anti_aliasing drawn before the UI passes snapshots the
    // pre-UI "ldr" into "anti_aliased_ldr", composite binds to that snapshot,
    // and every UI pass's "ldr" write is silently dropped.
    let mut pipeline = pipeline_of(&[
        "acacia::opaque",
        "acacia::tonemap",
        "acacia::ui_world_space",
        "acacia::ui_screen_camera",
        "acacia::ui_overlay",
        "acacia::composite",
    ]);

    let config = config(
        "acacia.render.renderer3d",
        vec![("acacia::anti_aliasing", true, Table::new())],
    );

    merge_pipeline_config_into(&config, &mut pipeline, &builtins())
        .expect("absent anti_aliasing merges into a 3D baseline");

    let ids: Vec<&str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::opaque",
            "acacia::tonemap",
            "acacia::ui_world_space",
            "acacia::ui_screen_camera",
            "acacia::ui_overlay",
            "acacia::anti_aliasing",
            "acacia::composite"
        ]
    );
}

#[test]
fn two_d_insert_places_anti_aliasing_before_composite() {
    // The regression: anti_aliasing writes "anti_aliased_ldr" for composite to
    // read, so an insert after composite orphans that write and the frame graph
    // refuses to execute.
    let mut pipeline = pipeline_of(&["acacia::sprites", "acacia::tonemap", "acacia::composite"]);

    let config = config(
        "acacia.render.renderer2d",
        vec![("acacia::anti_aliasing", true, Table::new())],
    );

    merge_pipeline_config_into(&config, &mut pipeline, &builtins()).expect("absent anti_aliasing merges");

    let ids: Vec<&str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::sprites",
            "acacia::tonemap",
            "acacia::anti_aliasing",
            "acacia::composite"
        ]
    );
}

#[test]
fn two_d_baseline_merges_the_full_authored_post_chain() {
    // The shape a 2D-only player boots with: the shared post chain installed
    // before the 2D package plugins, then the swapchain overlay after composite.
    let mut pipeline = pipeline_of(&["acacia::sprites", "acacia::tonemap", "acacia::composite"]);
    pipeline.add_feature(frame_overlay("baseline"));

    let config = config(
        "acacia.render.renderer2d",
        vec![
            ("acacia::sprites", true, Table::new()),
            ("acacia::bloom", true, Table::new()),
            ("acacia::tonemap", true, Table::new()),
            ("acacia::anti_aliasing", true, Table::new()),
            ("acacia::composite", true, Table::new()),
        ],
    );

    merge_pipeline_config_into(&config, &mut pipeline, &builtins()).expect("full authored 2D post chain merges");

    let built: Vec<(&str, String)> = pipeline.feature_info().into_iter().map(|f| (f.id, f.name)).collect();
    assert_eq!(
        built,
        [
            ("acacia::sprites", "baseline"),
            ("acacia::bloom", "rebuilt"),
            ("acacia::tonemap", "baseline"),
            ("acacia::anti_aliasing", "rebuilt"),
            ("acacia::composite", "baseline"),
            ("acacia::ui_overlay", "baseline")
        ]
        .map(|(id, name)| (id, name.to_owned())),
        "only the absent features are constructed"
    );
}

#[test]
fn carried_features_land_at_their_places_with_their_enabled_state() {
    let mut previous = AcaciaRenderer::new();
    let plugin = |id, place| {
        Box::new(TaggedFeature {
            id,
            tag: "previous",
            place,
        })
    };
    previous.add_feature_enabled(
        plugin("plugin::cull", Some((RenderPassEvent::BeforeRendering, 100))),
        false,
    );
    previous.add_feature(plugin(
        "plugin::history",
        Some((RenderPassEvent::AfterTransparents, 200)),
    ));
    previous.add_feature(plugin("plugin::unplaced", None));
    // Placed by its authored entry: it carries that place, not its own.
    let moved = crate::AcaciaRenderFeatureConfig {
        id: "plugin::moved".into(),
        enabled: true,
        settings: Table::new(),
        event: Some(RenderPassEvent::Shadows),
        order: Some(50),
    };
    add_configured_feature(&mut previous, plugin("plugin::moved", None), &moved).expect("the entry names an event");
    for id in ["acacia::shadow", "acacia::opaque", "acacia::ssr", "acacia::composite"] {
        previous.add_feature(tagged(id, "previous"));
    }
    let mut pipeline = pipeline_of(&[
        "acacia::shadow",
        "acacia::opaque",
        "acacia::transparent",
        "acacia::tonemap",
        "acacia::composite",
    ]);

    // `acacia::ssr` is a built-in, carried at its own place like the rest.
    carry_over_features(&mut pipeline, previous, |id| {
        id.starts_with("plugin::") || id == "acacia::ssr"
    });

    let info = pipeline.feature_info();
    assert_eq!(
        info.iter().map(|f| (f.id, f.enabled)).collect::<Vec<_>>(),
        [
            ("plugin::cull", false),
            ("acacia::shadow", true),
            ("plugin::moved", true),
            ("acacia::ssr", true),
            ("acacia::opaque", true),
            ("acacia::transparent", true),
            ("plugin::history", true),
            ("acacia::tonemap", true),
            ("acacia::composite", true),
            ("plugin::unplaced", true),
        ]
    );
}

mod default_aa;
mod placement;
