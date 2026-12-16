/// The pass the 2D render plugin draws a 3D camera's sprites in.
const WORLD_SPRITES: &str = "acacia::world_sprites";

/// A 3D pipeline in the order the material and 2D render plugins register
/// it, the passes a config cannot name between the builtin ones
/// `BUILTIN_RENDERER` names. The 2D render plugin inserts the world sprites
/// at their canonical rank, before the exposure meter.
const PLUGIN_BASELINE: [&str; 21] = [
    "acacia::skinned_mesh_deform",
    "acacia::shadow",
    "acacia::light_clusters",
    "acacia::gbuffer",
    "acacia::depth_normal_prepass",
    "acacia::deferred_lighting",
    "acacia::unlit_gpu_cull",
    "acacia::opaque",
    "acacia::forward_opaque_pbr",
    "acacia::object_motion",
    "acacia::sky",
    "acacia::scene_color_copy",
    "acacia::forward_transmissive",
    "acacia::transparent",
    WORLD_SPRITES,
    "acacia::exposure",
    "acacia::immediate_depth",
    "acacia::temporal_anti_aliasing",
    "acacia::tonemap",
    "acacia::composite",
    "acacia::immediate_overlay",
];

/// A deferred renderer naming every builtin feature of `PLUGIN_BASELINE`.
const BUILTIN_RENDERER: &[u8] = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::shadow"
enabled = true

[[features]]
id = "acacia::light_clusters"
enabled = true

[[features]]
id = "acacia::gbuffer"
enabled = true

[[features]]
id = "acacia::deferred_lighting"
enabled = true

[[features]]
id = "acacia::opaque"
enabled = true

[[features]]
id = "acacia::sky"
enabled = true

[[features]]
id = "acacia::transparent"
enabled = true

[[features]]
id = "acacia::world_sprites"
enabled = true

[[features]]
id = "acacia::temporal_anti_aliasing"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

#[test]
fn apply_config_carries_plugin_features_to_where_the_merge_places_them() {
    let mut baseline = AcaciaRenderPipeline::new();
    for id in PLUGIN_BASELINE
        .into_iter()
        .filter(|&id| id != WORLD_SPRITES)
    {
        baseline.add_feature(Box::new(TestFeature {
            id,
            display_name: id,
        }));
    }
    acacia_render::config::insert_feature_in_canonical_order(
        &mut baseline,
        Box::new(TestFeature {
            id: WORLD_SPRITES,
            display_name: WORLD_SPRITES,
        }),
    );
    let registry = populated_registry();
    let registry = {
        let mut registry = registry;
        registry.register(WORLD_SPRITES, |_, _| {
            Ok(Box::new(TestFeature {
                id: WORLD_SPRITES,
                display_name: WORLD_SPRITES,
            }))
        });
        registry
    };
    let source = std::str::from_utf8(BUILTIN_RENDERER).unwrap();
    let value: acacia_binary::Value = toml::from_str(source).unwrap();
    let config =
        acacia_render::AcaciaRendererConfig::from_binary(&acacia_binary::binary_value::encode(&value).unwrap())
            .unwrap();
    let mut merged = baseline.clone();
    acacia_render::config::merge_pipeline_config_into(
        &config,
        &mut merged,
        |id, settings, context| {
            registry
                .construct(id, settings, context)
                .map_err(|error| Box::new(error) as Box<dyn std::error::Error + Send + Sync>)
        },
    )
    .unwrap_or_else(|error| panic!("{error}"));

    let mut world = World::new();
    world.insert_resource(baseline);
    world.insert_resource(registry);
    let (replaced, status) = enter_world(&mut world, |_| {
        let status = apply_config(BUILTIN_RENDERER);
        let replaced: Vec<String> = (0..acacia_render_pipeline_get_feature_count())
            .map(feature_id)
            .collect();
        (replaced, status)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    let merged: Vec<&str> = merged.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(merged, PLUGIN_BASELINE);
    assert_eq!(replaced, PLUGIN_BASELINE);
}
