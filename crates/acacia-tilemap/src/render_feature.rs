//! `TilemapRenderFeature` — the render-graph integration point for the
//! tilemap subsystem.
//!
//! Registered into the active `RenderPipeline` resource by
//! [`TilemapRenderPlugin`](crate::render_plugin::TilemapRenderPlugin). The
//! feature declares its produced slot (`hdr` color attachment, shared with
//! the sprite path so 2D draws composite cleanly) and adds a `tilemap_forward`
//! pass to the render graph during `build`.
//!
//! The full GPU draw machinery (cached pipeline, per-tilemap storage buffer
//! upload, atlas bind groups, draw-call emission) lands in a follow-on
//! commit alongside the pixel-snapshot integration test — it mirrors the
//! sprite story where `feature/sprite-pipeline` shipped the data path
//! before `feature/sprite-rendering` finished the GPU side. For now the
//! pass is registered with a no-op execute callback so the render graph
//! still compiles end-to-end and downstream features that depend on the
//! produced slot can be wired against this feature.

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;

/// Stable id used by the render pipeline registry. Matches the `acacia::*`
/// namespace convention established by [`acacia_sprite::SpriteRenderFeature`].
pub const TILEMAP_FEATURE_ID: &str = "acacia::tilemap";

pub struct TilemapRenderFeature;

impl RenderFeature for TilemapRenderFeature {
    fn id(&self) -> &'static str {
        TILEMAP_FEATURE_ID
    }

    fn name(&self) -> &str {
        "Tilemap Renderer"
    }

    fn description(&self) -> &str {
        "Collects visible tiles per Tilemap component and renders them via a \
         storage-buffer-backed pass"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .hdr_format;

        graph.add_pass("tilemap_forward", |b| {
            // Write to `hdr` with the default `LoadOp::Load` so we composite
            // over anything earlier features produced (sprites, opaque 3D,
            // skybox).
            b.write_color("hdr", hdr_format);
            // The draw execute body lands with the GPU pipeline commit.
            // Until then the pass is registered but emits no draws —
            // `RenderGraph`'s default execute is a no-op, which is safe.
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_advertises_acacia_tilemap_id() {
        let feature = TilemapRenderFeature;
        assert_eq!(feature.id(), "acacia::tilemap");
    }

    #[test]
    fn feature_produces_hdr_color_slot() {
        let feature = TilemapRenderFeature;
        let slots = feature.produces();
        assert_eq!(slots.len(), 1);
        assert!(matches!(&slots[0], PipelineSlot::Color(name) if name == "hdr"));
    }
}
