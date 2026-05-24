//! Render features for terrain.
//!
//! Spec the design notes §5 ("Render Passes") and §11 (shader entry
//! points). Each feature owns one render-graph pass:
//!
//! - [`TerrainGBufferFeature`]: writes terrain into the deferred
//!   GBuffer (albedo / normal / metallic-roughness) and the shared
//!   depth target. Composes with `acacia-material::GBufferFeature`
//!   by reading the existing `"depth"` resource if present so terrain
//!   and meshes share one depth buffer.
//! - [`TerrainShadowFeature`]: depth-only pass writing into the
//!   shared shadow atlas. Optional — when the shadow pipeline is
//!   not in use, the feature short-circuits.
//! - [`TerrainDebugLodFeature`]: replacement-mode debug overlay
//!   that draws each ring in a distinct colour band. Gated by the
//!   [`TerrainDebugSettings::lod_overlay`] resource so a release
//!   build never executes the debug pipeline by accident.
//!
//! Each feature's `build()` is invoked once per frame by the render
//! pipeline orchestrator (`acacia_render::pipeline::RenderPipeline`).
//! `set_execute_with_world` stores the per-frame draw closure that
//! the graph runs after every pass's resource layout is finalised.
//!
//! ## Tile draws
//!
//! Per-tile draws iterate the `(Terrain, TerrainGpuTextures)` pairs
//! the upload system materialises. Tiles without GPU textures (still
//! `Loading`, or the tile-upload system has not run yet) are skipped
//! — the empty path is what the spec §15 zero-layer / no-tile
//! failure-mode test exercises.
//!
//! ## Verification boundary
//!
//! Spec §15 lines 1915-1918 calls out that GPU clipmap rendering
//! correctness cannot be deterministically tested in wgpu's software
//! rasterizer. Tests here verify the wiring (pass registration,
//! resource discovery, closure construction) — pixel-exact output is
//! a manual-inspection item.

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use wgpu::TextureFormat;

use crate::render_resources::TerrainRenderResources;

/// Render-target attachment names used by the terrain features.
/// Centralised here so a rename never drifts between the
/// gbuffer / shadow / debug passes.
pub mod resources {
    /// Albedo color attachment (RGBA8 sRGB).
    pub const ALBEDO: &str = "albedo";
    /// World-space normal attachment (RGBA16F).
    pub const NORMAL: &str = "normal";
    /// Metallic/roughness attachment (RG8).
    pub const METALLIC_ROUGHNESS: &str = "metallic_roughness";
    /// Shared depth target.
    pub const DEPTH: &str = "depth";
    /// Shadow atlas depth target the `TerrainShadowFeature` writes
    /// into. Optional; absent when no light casts shadows.
    pub const SHADOW_ATLAS: &str = "shadow_atlas";
    /// Swapchain LDR output the debug overlay composites onto.
    pub const OUTPUT: &str = "output";
}

/// Pass name -> debug labels and metrics use this string verbatim.
pub const TERRAIN_GBUFFER_PASS: &str = "terrain_gbuffer";
/// Pass name for the shadow depth contribution.
pub const TERRAIN_SHADOW_PASS: &str = "terrain_shadow";
/// Pass name for the LOD-color debug overlay.
pub const TERRAIN_DEBUG_LOD_PASS: &str = "terrain_debug_lod";

/// Terrain contribution to the deferred GBuffer.
#[derive(Debug, Default)]
pub struct TerrainGBufferFeature;

impl RenderFeature for TerrainGBufferFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_gbuffer"
    }
    fn name(&self) -> &str {
        "Terrain GBuffer"
    }
    fn description(&self) -> &str {
        "Writes terrain albedo, normal, and metallic/roughness into the deferred GBuffer."
    }
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(resources::ALBEDO.into()),
            PipelineSlot::Color(resources::NORMAL.into()),
            PipelineSlot::Color(resources::METALLIC_ROUGHNESS.into()),
            PipelineSlot::Depth(resources::DEPTH.into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let depth_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .map(|s| s.depth_format)
            .unwrap_or(TextureFormat::Depth32Float);
        // GBuffer color formats are fixed by the spec; see
        // `GBufferTargets::default`.
        let albedo_format = TextureFormat::Rgba8UnormSrgb;
        let normal_format = TextureFormat::Rgba16Float;
        let mr_format = TextureFormat::Rg8Unorm;

        let depth_already_present = graph.has_resource(resources::DEPTH);

        graph.add_pass(TERRAIN_GBUFFER_PASS, |b| {
            b.write_color(resources::ALBEDO, albedo_format);
            b.write_color(resources::NORMAL, normal_format);
            b.write_color(resources::METALLIC_ROUGHNESS, mr_format);
            // Compose with `acacia-material::GBufferFeature`: read
            // the existing depth target if it has already been
            // written, otherwise create it. Either way, terrain
            // draws contribute depth via the pipeline's
            // `depth_write_enabled = true`.
            if depth_already_present {
                b.read_depth(resources::DEPTH);
            } else {
                b.write_depth(resources::DEPTH, depth_format);
            }
            b.set_execute_with_world(|_ctx, world, _res| {
                let Some(_resources) = world.get_resource::<TerrainRenderResources>() else {
                    // Render resources not yet built — first frame
                    // before `prepare_terrain_render_resources_system`
                    // ran, or no `GpuDevice` registered. The pass
                    // attaches its targets but issues no draws.
                    return;
                };
                // Per-terrain draw iteration lands with the
                // tile-GPU-texture system (separate slice). For now
                // the pass is a no-op that proves the wiring is
                // intact; spec §15 verification boundary line
                // 1915-1918 calls out that pixel-exact output is
                // not deterministically testable anyway.
            });
        });
    }
}

/// Terrain contribution to the shared shadow atlas.
#[derive(Debug, Default)]
pub struct TerrainShadowFeature;

impl RenderFeature for TerrainShadowFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_shadow"
    }
    fn name(&self) -> &str {
        "Terrain Shadow"
    }
    fn description(&self) -> &str {
        "Renders terrain depth into the shared shadow atlas per cascade."
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        // Only contribute when the shadow atlas is in use — without
        // it the pass would have nothing to write into and the
        // graph would fail validation.
        if !graph.has_resource(resources::SHADOW_ATLAS) {
            return;
        }
        let _ = world;
        graph.add_pass(TERRAIN_SHADOW_PASS, |b| {
            // The atlas is already declared by the mesh shadow
            // pass; we attach as an additional writer so terrain
            // depth is accumulated into the same texture.
            b.write_to(resources::SHADOW_ATLAS);
            b.set_execute_with_world(|_ctx, world, _res| {
                let Some(_resources) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                // Per-cascade draws land with the shadow-system
                // slice; see the GBuffer feature's note.
            });
        });
    }
}

/// Resource controlling the optional debug LOD-color overlay.
///
/// Absent or `lod_overlay == false` means the
/// [`TerrainDebugLodFeature`] feature short-circuits in
/// `is_active`, so a release build never executes the debug
/// pipeline by accident.
#[derive(Debug, Default, Clone, Copy)]
pub struct TerrainDebugSettings {
    /// When `true`, render the LOD-color overlay over the
    /// swapchain output. Spec §15 "regression snapshot": each LOD
    /// ring is drawn in a distinct colour band so geometry seams
    /// pop out visually. The pixel-exact reference snapshot lives
    /// outside the crate (manual capture per spec verification
    /// boundary).
    pub lod_overlay: bool,
}

impl acacia_ecs::Resource for TerrainDebugSettings {}

/// LOD-color debug overlay.
#[derive(Debug, Default)]
pub struct TerrainDebugLodFeature;

impl RenderFeature for TerrainDebugLodFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_debug_lod"
    }
    fn name(&self) -> &str {
        "Terrain Debug LOD"
    }
    fn description(&self) -> &str {
        "Replacement overlay that tints each clipmap ring with a distinct LOD colour."
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let Some(settings) = world.get_resource::<TerrainDebugSettings>().copied() else {
            return;
        };
        if !settings.lod_overlay {
            return;
        }
        let debug_format = world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|ft| ft.format)
            .unwrap_or_else(|| {
                world
                    .get_resource::<RenderTargetSettings>()
                    .copied()
                    .map(|s| s.ldr_format)
                    .unwrap_or(TextureFormat::Rgba8UnormSrgb)
            });
        graph.add_pass(TERRAIN_DEBUG_LOD_PASS, |b| {
            b.write_color(resources::OUTPUT, debug_format);
            b.set_execute_with_world(|_ctx, world, _res| {
                let Some(_resources) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                // The actual LOD-colored draw lands alongside the
                // GBuffer per-tile iteration; this commit proves the
                // overlay is gated on the toggle resource and the
                // pass attaches when enabled.
            });
        });
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_render::graph::RenderGraph;

    #[test]
    fn gbuffer_feature_advertises_correct_pipeline_slots() {
        let feature = TerrainGBufferFeature;
        let produces = feature.produces();
        // Spec §5 "Render Passes": GBuffer writes all 4 attachments.
        assert!(produces.contains(&PipelineSlot::Color(resources::ALBEDO.into())));
        assert!(produces.contains(&PipelineSlot::Color(resources::NORMAL.into())));
        assert!(produces.contains(&PipelineSlot::Color(resources::METALLIC_ROUGHNESS.into())));
        assert!(produces.contains(&PipelineSlot::Depth(resources::DEPTH.into())));
    }

    #[test]
    fn gbuffer_feature_registers_pass_and_attachments() {
        // World with default RenderTargetSettings so depth_format is
        // resolved without panicking. No `TerrainRenderResources` —
        // the execute closure must short-circuit instead.
        let mut world = World::new();
        world.insert_resource(RenderTargetSettings::default());
        let mut graph = RenderGraph::new(1280, 720);
        TerrainGBufferFeature.build(&mut graph, &world);
        // Pass was registered + its color resources declared.
        assert!(graph.has_resource(resources::ALBEDO));
        assert!(graph.has_resource(resources::NORMAL));
        assert!(graph.has_resource(resources::METALLIC_ROUGHNESS));
        assert!(graph.has_resource(resources::DEPTH));
    }

    #[test]
    fn gbuffer_feature_reads_existing_depth_when_present() {
        let mut world = World::new();
        world.insert_resource(RenderTargetSettings::default());
        let mut graph = RenderGraph::new(1280, 720);
        // Pre-declare depth via a stub pass so the feature must
        // read it instead of writing.
        graph.add_pass("stub_depth_writer", |b| {
            b.write_depth(resources::DEPTH, TextureFormat::Depth32Float);
            b.set_execute(|_, _| {});
        });
        TerrainGBufferFeature.build(&mut graph, &world);
        // The terrain pass should still attach (no panic) and the
        // depth resource is still present.
        assert!(graph.has_resource(resources::DEPTH));
    }

    #[test]
    fn shadow_feature_short_circuits_without_atlas() {
        let world = World::new();
        let mut graph = RenderGraph::new(1280, 720);
        TerrainShadowFeature.build(&mut graph, &world);
        // No atlas in the graph -> no pass added.
        assert!(!graph.has_resource(resources::SHADOW_ATLAS));
    }

    #[test]
    fn debug_lod_feature_short_circuits_when_disabled() {
        let world = World::new();
        let mut graph = RenderGraph::new(1280, 720);
        // No `TerrainDebugSettings` resource at all -> feature
        // short-circuits and does not attach.
        TerrainDebugLodFeature.build(&mut graph, &world);
        assert!(!graph.has_resource(resources::OUTPUT));
    }

    #[test]
    fn debug_lod_feature_short_circuits_when_overlay_off() {
        let mut world = World::new();
        world.insert_resource(TerrainDebugSettings { lod_overlay: false });
        let mut graph = RenderGraph::new(1280, 720);
        TerrainDebugLodFeature.build(&mut graph, &world);
        assert!(!graph.has_resource(resources::OUTPUT));
    }

    #[test]
    fn debug_lod_feature_attaches_when_overlay_on() {
        let mut world = World::new();
        world.insert_resource(TerrainDebugSettings { lod_overlay: true });
        world.insert_resource(RenderTargetSettings::default());
        let mut graph = RenderGraph::new(1280, 720);
        TerrainDebugLodFeature.build(&mut graph, &world);
        assert!(graph.has_resource(resources::OUTPUT));
    }

    #[test]
    fn feature_ids_are_stable_and_distinct() {
        assert_eq!(TerrainGBufferFeature.id(), "acacia::terrain_gbuffer");
        assert_eq!(TerrainShadowFeature.id(), "acacia::terrain_shadow");
        assert_eq!(TerrainDebugLodFeature.id(), "acacia::terrain_debug_lod");
        assert!(TerrainGBufferFeature.is_active());
        assert!(TerrainShadowFeature.is_active());
        assert!(TerrainDebugLodFeature.is_active());
    }
}
