use acacia_render::{PipelineSlot, RenderingPath, RenderingPaths};

/// A forward renderer that turns on a deferred decal chain, with SSAO off.
const FORWARD_DECAL_RENDERER: &[u8] = br#"type = "AcaciaRendererAsset3D"
rendering_path = 0

[[features]]
id = "acacia::light_clusters"
enabled = true

[[features]]
id = "acacia::gbuffer"
enabled = true

[[features]]
id = "acacia::depth_copy"
enabled = true

[[features]]
id = "acacia::decals"
enabled = true

[[features]]
id = "acacia::ssao"
enabled = false

[[features]]
id = "acacia::deferred_lighting"
enabled = true

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

/// The material plugin's depth-normal prepass: the depth and normals the
/// screen-space features read on the forward paths, drawn on demand.
struct DepthNormalPrepass;

impl RenderFeature for DepthNormalPrepass {
    fn id(&self) -> &'static str {
        "acacia::depth_normal_prepass"
    }
    fn name(&self) -> &str {
        "Depth-Normal Prepass"
    }
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Forward).with(RenderingPath::ForwardPlus)
    }
    fn drawn_on_demand(&self) -> bool {
        true
    }
}

/// The pipeline the material plugin registers, as far as a forward renderer
/// replacing it reads it: the G-buffer, and the prepass after it.
fn plugin_pipeline() -> RenderPipeline {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::gbuffer",
        display_name: "G-Buffer",
    }));
    pipeline.add_feature(Box::new(DepthNormalPrepass));
    pipeline
}

#[test]
fn apply_config_draws_a_forward_renderer_without_its_deferred_features() {
    let mut world = setup_empty();
    world.insert_resource(plugin_pipeline());
    enter_world(&mut world, |_| {

        let status = unsafe {
            acacia_render_pipeline_apply_config(
                FORWARD_DECAL_RENDERER.as_ptr(),
                FORWARD_DECAL_RENDERER.len() as i32,
            )
        };

        assert_eq!(status, StatusCode::Ok);
        let drawn: Vec<(String, u8)> = (0..acacia_render_pipeline_get_feature_count())
            .map(|index| {
                (
                    feature_id(index),
                    acacia_render_pipeline_get_feature_enabled(index),
                )
            })
            .collect();
        let drawn: Vec<(&str, u8)> = drawn.iter().map(|(id, on)| (id.as_str(), *on)).collect();
        assert_eq!(
            drawn,
            [
                ("acacia::light_clusters", 1),
                ("acacia::gbuffer", 0),
                // Carried over, and drawn for the depth copy.
                ("acacia::depth_normal_prepass", 1),
                ("acacia::depth_copy", 1),
                ("acacia::decals", 0),
                ("acacia::ssao", 0),
                ("acacia::deferred_lighting", 0),
                ("acacia::opaque_unlit", 1),
                ("acacia::tonemap", 1),
                ("acacia::composite", 1),
            ]
        );

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_reports_each_deferred_feature_a_forward_renderer_turns_on() {
    let source = std::str::from_utf8(FORWARD_DECAL_RENDERER).unwrap();
    let value: acacia_binary::Value = toml::from_str(source).unwrap();
    let config =
        acacia_render::PipelineConfig::from_binary(&acacia_binary::binary_value::encode(&value))
            .unwrap();
    let registry = populated_registry();

    let built = super::builder::build_pipeline_from_config(
        &config,
        Some(plugin_pipeline()),
        |id, settings, context| registry.construct(id, settings, context),
    )
    .unwrap_or_else(|error| panic!("{error}"));

    // SSAO is off, and the depth copy draws from the prepass, so only the
    // three the renderer turns on are reported.
    assert_eq!(built.dropped.len(), 3, "{:?}", built.dropped);
    for id in [
        "acacia::gbuffer",
        "acacia::decals",
        "acacia::deferred_lighting",
    ] {
        assert!(
            built
                .dropped
                .iter()
                .any(|message| message.contains(&format!("\"{id}\"")) && message.contains("Forward")),
            "{id}: {:?}",
            built.dropped
        );
    }
}

#[test]
fn apply_config_rejects_a_forward_renderer_whose_depth_copy_has_no_prepass() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {

        let status = unsafe {
            acacia_render_pipeline_apply_config(
                FORWARD_DECAL_RENDERER.as_ptr(),
                FORWARD_DECAL_RENDERER.len() as i32,
            )
        };

        // Nothing before the depth copy draws the depth it copies.
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 0);

    })
    .expect("no world is bound");
}
