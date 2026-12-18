use acacia_ecs::World;
use acacia_render::{PipelineSlot, RenderGraph, RenderPassEvent, RenderingPath, RenderingPaths};

use super::*;

const FORWARD_DECAL_RENDERER: &[u8] = br#"type = "AcaciaRenderer3DAsset"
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
id = "acacia::decal"
enabled = true

[[features]]
id = "acacia::ssao"
enabled = false

[[features]]
id = "acacia::deferred_lighting"
enabled = true

[[features]]
id = "acacia::opaque"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

/// A stand-in for the built-in feature `id`, drawing at its event and order.
struct TestFeature {
    id: &'static str,
}

impl AcaciaRenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(self.place().0)
    }

    fn order(&self) -> i32 {
        self.place().1
    }

    fn name(&self) -> &str {
        self.id
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}

    fn rendering_paths(&self) -> RenderingPaths {
        match self.id {
            "acacia::gbuffer" | "acacia::decal" | "acacia::deferred_lighting" => {
                RenderingPaths::only(RenderingPath::Deferred)
            }
            _ => RenderingPaths::ALL,
        }
    }
}

impl TestFeature {
    fn place(&self) -> (RenderPassEvent, i32) {
        match self.id {
            "acacia::light_clusters" => (RenderPassEvent::PrePasses, 100),
            "acacia::gbuffer" => (RenderPassEvent::GBuffer, 0),
            "acacia::depth_copy" => (RenderPassEvent::AfterGBuffer, 0),
            "acacia::decal" => (RenderPassEvent::AfterGBuffer, 100),
            "acacia::ssao" => (RenderPassEvent::AfterGBuffer, 200),
            "acacia::deferred_lighting" => (RenderPassEvent::DeferredLights, 0),
            "acacia::opaque" => (RenderPassEvent::Opaques, 0),
            "acacia::tonemap" => (RenderPassEvent::PostProcessing, 500),
            "acacia::composite" => (RenderPassEvent::Composite, 0),
            other => panic!("no stand-in for {other}"),
        }
    }
}

struct DepthNormalPrepass;

impl AcaciaRenderFeature for DepthNormalPrepass {
    fn id(&self) -> &'static str {
        "acacia::depth_normal_prepass"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::GBuffer)
    }

    fn order(&self) -> i32 {
        400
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

fn plugin_pipeline() -> AcaciaRenderer {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(TestFeature { id: "acacia::gbuffer" }));
    pipeline.add_feature(Box::new(DepthNormalPrepass));
    pipeline
}

fn feature(id: &str) -> Result<Box<dyn AcaciaRenderFeature>, String> {
    let id = match id {
        "acacia::light_clusters" => "acacia::light_clusters",
        "acacia::gbuffer" => "acacia::gbuffer",
        "acacia::depth_copy" => "acacia::depth_copy",
        "acacia::decal" => "acacia::decal",
        "acacia::ssao" => "acacia::ssao",
        "acacia::deferred_lighting" => "acacia::deferred_lighting",
        "acacia::opaque" => "acacia::opaque",
        "acacia::tonemap" => "acacia::tonemap",
        "acacia::composite" => "acacia::composite",
        id => return Err(format!("unexpected feature ID: {id}")),
    };
    Ok(Box::new(TestFeature { id }))
}

#[test]
fn forward_renderers_report_enabled_deferred_features() {
    let source = std::str::from_utf8(FORWARD_DECAL_RENDERER).unwrap();
    let value: acacia_binary::Value = toml::from_str(source).unwrap();
    let config = AcaciaRendererConfig::from_binary(&acacia_binary::binary_value::encode(&value).unwrap()).unwrap();
    let built = build_pipeline_from_config(&config, Some(plugin_pipeline()), |id, _, _| feature(id))
        .unwrap_or_else(|error| panic!("{error}"));

    assert_eq!(built.dropped.len(), 3, "{:?}", built.dropped);
    for id in ["acacia::gbuffer", "acacia::decal", "acacia::deferred_lighting"] {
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
fn skinned_mesh_deform_is_recognized_as_unsupported_authored_feature() {
    let source = r#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::skinned_mesh_deform"
enabled = true
"#;
    let value: acacia_binary::Value = toml::from_str(source).unwrap();
    let config = AcaciaRendererConfig::from_binary(&acacia_binary::binary_value::encode(&value).unwrap()).unwrap();
    let error = build_pipeline_from_config(&config, None, |id, _, _| feature(id))
        .err()
        .expect("enabled unsupported feature must fail");
    assert!(
        error.contains("acacia::skinned_mesh_deform") && error.contains("not supported"),
        "expected unsupported-feature error for acacia::skinned_mesh_deform, got: {error}"
    );
}
