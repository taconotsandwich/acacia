use acacia_binary::Table;

use crate::feature::FeatureInfo;
use crate::{RenderFeature, RenderPipeline};

use super::rendering_path::{authored_rendering_path, shape_for_rendering_path};
use super::validation::{is_2d_renderer_config, validate_renderer_asset_type};
use super::{PipelineConfig, RendererContext};

/// Canonical pipeline ordering rank for a builtin feature id. Lower ranks sort
/// earlier. Derived from the same ordering knowledge `validate_authored_pipeline_order`
/// encodes (shadow/lighting before opaque; opaque before skybox/transparent;
/// the hdr post-process passes before tonemap; tonemap before the UI passes;
/// the UI passes before anti_aliasing; anti_aliasing before composite).
/// `acacia::contact_shadows` and `acacia::ssr` both read the depth and normals
/// and neither reads what the other writes, so either order draws the same
/// frame. `acacia::ssr` sorts second because the advanced plugin registers it
/// second; a merge then keeps the order the plugin chose.
/// `acacia::depth_of_field` blurs `hdr` by the depth its meshes drew, so it
/// sorts after them and before the sprites, which have no depth to blur by.
/// `acacia::world_sprites` draws the sprites a 3D camera sees into `hdr` among
/// its meshes, so it sorts before the post effects; `acacia::exposure` meters
/// that `hdr` once every scene pass drew it, before bloom spreads light over
/// it; `acacia::sprites`, a `Camera2D`'s layer, draws on `ldr` after tonemap.
/// `acacia::temporal_aa` resolves the `hdr` every scene pass drew over frames
/// and publishes `temporal_hdr` in its place, so it sorts after the sprites
/// and the exposure meter, which meters the frame's own light, and before
/// bloom, so what follows sees the resolved colour.
/// `acacia::object_motion` tests the objects that moved against the depth
/// every opaque pass drew, so it sorts after them and before the sky.
/// `acacia::water`, which the water plugin places, draws its surfaces into
/// `hdr` and `depth` after the sky and before the transparent pass, so what
/// follows sees the water.
/// `acacia::terrain_gbuffer` writes the terrain into the G-buffer the material
/// pass writes, so it sorts after `acacia::gbuffer` and before every pass that
/// reads the G-buffer. It is not authorable, so the merge never inserts it; the
/// rank places it where the terrain plugin inserts it and where a carried-over
/// pipeline keeps it. The other plugin-defined ids that are not authorable
/// (`acacia::*_gpu_cull`, the other `acacia::terrain_*`) are intentionally
/// absent: the merge never inserts them, it only preserves the ones the plugins
/// placed.
///
/// `acacia::anti_aliasing` sorts *after* every UI pass for the same reason it
/// does in [`canonical_2d_feature_rank`]: the UI passes read and write `ldr`,
/// anti-aliasing resolves `ldr` into `anti_aliased_ldr`, and `acacia::composite`
/// binds to `anti_aliased_ldr` whenever that resource exists. Anti-aliasing must
/// therefore be the last `ldr` consumer before composite, or every `ldr` write
/// registered after it -- the whole HUD -- silently never reaches the frame.
///
/// Returns `None` for ids with no canonical home, which makes an *insert* of
/// such an id a loud error rather than a silent append.
pub(crate) fn canonical_feature_rank(id: &str) -> Option<u32> {
    let rank = match id {
        "acacia::shadow_csm" => 10,
        "acacia::terrain_shadow" => 12,
        "acacia::reflection_probes" => 15,
        "acacia::light_clusters" => 20,
        "acacia::gbuffer" => 30,
        "acacia::terrain_gbuffer" => 35,
        "acacia::depth_copy" => 40,
        "acacia::decals" => 50,
        "acacia::ssao" => 60,
        "acacia::contact_shadows" => 65,
        "acacia::ssr" => 67,
        "acacia::deferred_lighting" => 70,
        "acacia::subsurface" => 75,
        "acacia::opaque_unlit" => 80,
        "acacia::terrain_forward" => 85,
        "acacia::object_motion" => 87,
        "acacia::volumetric" => 88,
        "acacia::sky" => 90,
        "acacia::water" => 95,
        "acacia::transparent" => 100,
        "acacia::depth_of_field" => 115,
        "acacia::world_sprites" => 120,
        "acacia::ssr_scene_history" => 124,
        "acacia::exposure" => 125,
        "acacia::temporal_aa" => 127,
        "acacia::motion_blur" => 128,
        "acacia::bloom" => 130,
        "acacia::color_grading" => 140,
        "acacia::tonemap" => 150,
        "acacia::sprites" => 165,
        "acacia::light2d" => 166,
        "acacia::ui_world_space" => 170,
        "acacia::ui_screen_camera" => 180,
        "acacia::ui_overlay" => 190,
        "acacia::anti_aliasing" => 195,
        "acacia::composite" => 200,
        _ => return None,
    };
    Some(rank)
}

/// Canonical ordering rank for a builtin feature id in a pure-2D pipeline, where
/// `acacia::sprites` paints `hdr`, the shared post effects resolve it to `ldr`,
/// and `acacia::composite` writes the frame the screen-space overlay paints over.
///
/// Every id a 2D chain can host has an entry here. A dimension-neutral feature
/// missing from this table would fall back to [`canonical_feature_rank`], and the
/// two tables are disjoint numbering spaces: a 3D rank compared against 2D ranks
/// places the feature arbitrarily, and can tie with an unrelated one.
///
/// The post effects keep the 3D relative order: bloom before color grading before
/// tonemap, and `acacia::anti_aliasing` after the UI passes that read and write
/// `ldr`, because it consumes `ldr` into `anti_aliased_ldr` and
/// `acacia::composite` prefers that resource, so an `ldr` write registered after
/// it never reaches the frame. What is 2D-specific is `acacia::ui_overlay`: here
/// it paints the swapchain *after* composite, so it is the one UI pass
/// anti-aliasing does not wait for.
fn canonical_2d_feature_rank(id: &str) -> Option<u32> {
    let rank = match id {
        "acacia::sprites" => 100,
        "acacia::bloom" => 105,
        "acacia::color_grading" => 110,
        "acacia::tonemap" => 115,
        "acacia::light2d" => 118,
        "acacia::ui_world_space" => 120,
        "acacia::ui_screen_camera" => 130,
        "acacia::anti_aliasing" => 140,
        "acacia::composite" => 150,
        "acacia::ui_overlay" => 160,
        _ => return None,
    };
    Some(rank)
}

fn canonical_feature_rank_in_context(id: &str, context: RendererContext) -> Option<u32> {
    match context {
        RendererContext::Renderer3D => canonical_feature_rank(id),
        RendererContext::Renderer2D => {
            canonical_2d_feature_rank(id).or_else(|| canonical_feature_rank(id))
        }
    }
}

/// Compute the insertion index for an absent authored feature so that it lands
/// at its canonical position relative to the features already in the pipeline.
///
/// `existing_ids` is the live pipeline's feature ids in order. The new feature is
/// placed before the first existing feature whose canonical rank is strictly
/// greater than the new feature's rank. Features the canonical table does not
/// know (e.g. plugin-only `acacia::lit_gpu_cull`) act as "rank +inf" anchors:
/// they never pull the insertion point earlier, so plugin features keep their
/// relative order. When every existing feature ranks lower (or is unknown and
/// thus skipped), the feature appends at the end.
#[cfg(test)]
pub(crate) fn canonical_insert_index(existing_ids: &[&str], new_rank: u32) -> usize {
    canonical_insert_index_in_context(existing_ids, new_rank, RendererContext::Renderer3D)
}

fn canonical_insert_index_in_context(
    existing_ids: &[&str],
    new_rank: u32,
    context: RendererContext,
) -> usize {
    for (index, id) in existing_ids.iter().enumerate() {
        if let Some(rank) = canonical_feature_rank_in_context(id, context) {
            if rank > new_rank {
                return index;
            }
        }
    }
    existing_ids.len()
}

/// Insert a plugin's `feature` into a 3D `pipeline` at its canonical position
/// among the features already there, or at the end when it has none.
pub fn insert_feature_in_canonical_order(
    pipeline: &mut RenderPipeline,
    feature: Box<dyn RenderFeature>,
) {
    let index = match canonical_feature_rank(feature.id()) {
        Some(rank) => {
            let info = pipeline.feature_info();
            let ids: Vec<&str> = info.iter().map(|f| f.id).collect();
            canonical_insert_index_in_context(&ids, rank, RendererContext::Renderer3D)
        }
        None => pipeline.feature_count(),
    };
    pipeline.insert_feature(index, feature);
}

fn canonical_replacement_index_in_context(
    existing_ids: &[&str],
    previous_index: usize,
    new_rank: u32,
    context: RendererContext,
) -> usize {
    let anchor = previous_index.min(existing_ids.len());
    let start = existing_ids[..anchor]
        .iter()
        .rposition(|id| canonical_feature_rank_in_context(id, context).is_none())
        .map_or(0, |index| index + 1);
    let end = existing_ids[anchor..]
        .iter()
        .position(|id| canonical_feature_rank_in_context(id, context).is_none())
        .map_or(existing_ids.len(), |offset| anchor + offset);
    start + canonical_insert_index_in_context(&existing_ids[start..end], new_rank, context)
}

/// True when the live pipeline is a *pure* 2D player shape: it hosts
/// `acacia::sprites` and neither of the 3D `acacia::opaque_unlit` /
/// `acacia::gbuffer` passes. This is a player-boot property, not a merge
/// precondition -- the editor's combined 2D+3D viewport hosts a 2D renderer
/// alongside the 3D chain without being pure 2D. The additive merge derives its
/// construction context from this predicate (a pure-2D baseline builds
/// swapchain-targeting variants; any other baseline builds the mid-chain "ldr"
/// variants).
fn baseline_is_pure_2d(info: &[FeatureInfo]) -> bool {
    info.iter().any(|f| f.id == "acacia::sprites")
        && !info.iter().any(|f| f.id == "acacia::opaque_unlit")
        && !info.iter().any(|f| f.id == "acacia::gbuffer")
}

/// Validate that the live pipeline can host an authored 2D renderer.
///
/// The only invariant the additive merge requires of it is that the live
/// pipeline hosts `acacia::sprites`: the baseline need not be a pure 2D player
/// shape, because a combined editor viewport pipeline is a legitimate host. A
/// 3D renderer has no such check: the merge shapes the pipeline for the
/// rendering path it names.
fn validate_sprites_host(config: &PipelineConfig, pipeline: &RenderPipeline) -> Result<(), String> {
    if !is_2d_renderer_config(config) || pipeline.has_feature("acacia::sprites") {
        return Ok(());
    }
    Err(
        "authored AcaciaRendererAsset2D does not match the plugin-assembled baseline; \
         the live pipeline does not host acacia::sprites"
            .to_string(),
    )
}

/// One resolved merge step, fully validated before any mutation occurs.
enum MergeOp {
    /// Keep the feature already present at `id`. The authored entry has an empty
    /// settings table, so it asserts participation, enablement, and canonical
    /// order only -- not configuration. The plugin-built instance (which embodies
    /// composition knowledge the registry constructor cannot see) is preserved
    /// and merely repositioned like a replacement, then re-enabled per the
    /// authored flag. No feature is constructed for this op.
    Keep {
        id: String,
        enabled: bool,
        rank: Option<u32>,
        context: RendererContext,
    },
    /// Replace the feature already present at `id` (authored config wins).
    Replace {
        id: String,
        feature: Box<dyn RenderFeature>,
        enabled: bool,
        rank: Option<u32>,
        context: RendererContext,
    },
    /// Insert an absent feature; its index is recomputed at apply time against
    /// the by-then-current pipeline so earlier inserts shift it correctly.
    Insert {
        id: String,
        feature: Box<dyn RenderFeature>,
        enabled: bool,
        rank: u32,
        context: RendererContext,
    },
}

/// Resolve the authored config into an ordered list of merge operations without
/// touching the pipeline. Every fallible step (the 2D host check, feature
/// construction via `build_feature`, canonical-position lookup) runs here, so
/// a returned `Ok` guarantees the subsequent apply cannot fail partway and
/// corrupt the live pipeline. Author-first additive semantics:
///   * Plugin-registered features are preserved untouched -- never removed,
///     never reordered relative to each other.
///   * An authored feature already present with a non-empty settings table:
///     rebuilt from those settings via `build_feature` and reinserted at its
///     canonical position when the feature has one.
///   * An authored feature already present with an empty settings table: the
///     entry asserts participation, enablement, and canonical order only, so the
///     plugin-built instance is kept (never reconstructed -- it carries
///     composition knowledge the registry constructor cannot see) and merely
///     repositioned, then re-enabled per the authored flag. `build_feature` is
///     not consulted, so a plugin-only present feature with no registered
///     constructor still merges.
///   * An authored feature absent but known to `build_feature` and with a
///     canonical position: constructed and inserted there.
///   * An authored feature id `build_feature` rejects, or with no canonical
///     home: loud error.
fn plan_authored_merge<F>(
    config: &PipelineConfig,
    pipeline: &RenderPipeline,
    mut build_feature: F,
) -> Result<Vec<MergeOp>, String>
where
    F: FnMut(&str, &Table, RendererContext) -> Result<Box<dyn RenderFeature>, String>,
{
    validate_renderer_asset_type(config)?;
    validate_sprites_host(config, pipeline)?;

    let present_ids: Vec<String> = pipeline
        .feature_info()
        .iter()
        .map(|f| f.id.to_string())
        .collect();

    let mut ops = Vec::with_capacity(config.features.len());
    // Derive the construction context from the LIVE pipeline's shape, not the
    // authored asset's dimension. A context-sensitive constructor (e.g.
    // `acacia::ui_overlay`) must target the chain the pipeline actually runs: a
    // pure-2D baseline builds swapchain-targeting variants, while any other
    // baseline -- including the editor's combined 2D+3D viewport, where composite
    // runs last -- builds the mid-chain "ldr" variants that validate before it.
    // In real players the config dimension and pipeline shape always coincide, so
    // this matches `renderer_context(config)` there.
    let context = if baseline_is_pure_2d(&pipeline.feature_info()) {
        RendererContext::Renderer2D
    } else {
        RendererContext::Renderer3D
    };
    for feature_config in &config.features {
        let id = feature_config.id.as_str();
        let rank = canonical_feature_rank_in_context(id, context);
        let present = present_ids.iter().any(|existing| existing == id);

        // A present feature whose authored settings table is empty asserts
        // participation, enablement, and order only. Keep the plugin-built
        // instance rather than reconstructing it from defaults: the constructor
        // cannot see the composition-sensitive choices the plugin baked in (e.g.
        // a 2D-only sprites pass targeting the swapchain rather than the ldr
        // intermediate). `build_feature` is intentionally not consulted here.
        if present && feature_config.settings.is_empty() {
            ops.push(MergeOp::Keep {
                id: id.to_string(),
                enabled: feature_config.enabled,
                rank,
                context,
            });
            continue;
        }

        let feature = build_feature(id, &feature_config.settings, context).map_err(|err| {
            format!("authored renderer references {err}; it cannot be merged into the pipeline")
        })?;

        if present {
            ops.push(MergeOp::Replace {
                id: id.to_string(),
                feature,
                enabled: feature_config.enabled,
                rank,
                context,
            });
        } else {
            let Some(rank) = rank else {
                return Err(format!(
                    "authored render feature \"{id}\" has no canonical pipeline position and \
                     cannot be inserted by the startup merge"
                ));
            };
            ops.push(MergeOp::Insert {
                id: id.to_string(),
                feature,
                enabled: feature_config.enabled,
                rank,
                context,
            });
        }
    }

    Ok(ops)
}

/// Apply pre-validated merge operations to the live pipeline. Infallible by
/// construction: every operation was resolved by [`plan_authored_merge`].
fn apply_authored_merge(ops: Vec<MergeOp>, pipeline: &mut RenderPipeline) {
    for op in ops {
        match op {
            MergeOp::Keep {
                id,
                enabled,
                rank,
                context,
            } => {
                let index = pipeline
                    .feature_index(&id)
                    .expect("planned Keep target must still be present");
                // Reuse the plugin-built instance instead of reconstructing it,
                // but reposition it with the same canonical math a Replace uses,
                // measured against the pipeline without it.
                if let Some(rank) = rank {
                    let info = pipeline.feature_info();
                    let existing_ids: Vec<&str> = info
                        .iter()
                        .map(|f| f.id)
                        .filter(|existing| *existing != id)
                        .collect();
                    let target =
                        canonical_replacement_index_in_context(&existing_ids, index, rank, context);
                    pipeline.move_feature(index, target);
                }
                pipeline.set_feature_enabled(&id, enabled);
            }
            MergeOp::Replace {
                id,
                feature,
                enabled,
                rank,
                context,
            } => {
                let index = pipeline
                    .feature_info()
                    .iter()
                    .position(|f| f.id == id)
                    .expect("planned Replace target must still be present");
                pipeline.remove_feature(&id);
                let index = if let Some(rank) = rank {
                    let existing_ids: Vec<&str> =
                        pipeline.feature_info().iter().map(|f| f.id).collect();
                    canonical_replacement_index_in_context(&existing_ids, index, rank, context)
                } else {
                    index.min(pipeline.feature_count())
                };
                pipeline.insert_feature(index, feature);
                pipeline.set_feature_enabled(&id, enabled);
            }
            MergeOp::Insert {
                id,
                feature,
                enabled,
                rank,
                context,
            } => {
                let existing_ids: Vec<&str> =
                    pipeline.feature_info().iter().map(|f| f.id).collect();
                let index = canonical_insert_index_in_context(&existing_ids, rank, context);
                pipeline.insert_feature(index, feature);
                pipeline.set_feature_enabled(&id, enabled);
            }
        }
    }
}

/// Merge an authored (compiled) renderer config additively into a live render
/// pipeline. This is the single pipeline-composition authority for the additive
/// startup/editor path.
///
/// Unlike a wholesale replace, this preserves the plugin-assembled baseline and
/// layers the authored renderer asset's features on top: authored configuration
/// wins for features already present, absent-but-known features are inserted at
/// their canonical position, and unknown ids are loud errors. The plugin-defined
/// GPU-cull/terrain passes a full replace cannot rebuild are carried through
/// untouched. The pipeline is then shaped for the rendering path the renderer
/// names, or for none when it is a 2D renderer or names none (see
/// [`RenderPipeline::shape_for`]), whatever path it was shaped for before:
/// each feature the renderer turns on that the path draws without comes back
/// as one message, and the pipeline draws without it.
///
/// `build_feature` constructs the concrete [`RenderFeature`] for an authored
/// feature id. It is injected because the concrete features live in crates that
/// depend on this one (`acacia-material`, `acacia-post`, ...), so they cannot be
/// referenced here directly. Planning validates every step before any mutation,
/// so an error leaves the pipeline untouched.
pub fn merge_pipeline_config_into<F>(
    config: &PipelineConfig,
    pipeline: &mut RenderPipeline,
    build_feature: F,
) -> Result<Vec<String>, String>
where
    F: FnMut(&str, &Table, RendererContext) -> Result<Box<dyn RenderFeature>, String>,
{
    let path = authored_rendering_path(config)?;
    let ops = plan_authored_merge(config, pipeline, build_feature)?;
    apply_authored_merge(ops, pipeline);
    if !is_2d_renderer_config(config) && pipeline.has_feature("acacia::temporal_aa") {
        let temporal_authored = config
            .features
            .iter()
            .any(|feature| feature.id == "acacia::temporal_aa");
        let screen_authored = config
            .features
            .iter()
            .any(|feature| feature.id == "acacia::anti_aliasing");
        // Applying a renderer again replaces its AA choice, including a
        // return from explicit screen AA to the available temporal default.
        if !temporal_authored {
            pipeline.set_feature_enabled("acacia::temporal_aa", !screen_authored);
        }
        if !screen_authored {
            pipeline.set_feature_enabled("acacia::anti_aliasing", false);
        }
    }
    let dropped = shape_for_rendering_path(config, path, pipeline);

    if let Err(errors) = pipeline.validate() {
        let message = errors
            .into_iter()
            .map(|error| error.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!(
            "render pipeline validation failed after additive merge: {message}"
        ));
    }

    Ok(dropped)
}

/// Carry the features of `previous` that `carry` accepts, each with its
/// enabled state, into `pipeline`, which a wholesale replace built in its
/// place. Each lands at its rank the way the merge inserts a feature. One the
/// canonical table ranks takes its own rank. One it does not, a pass a
/// plugin registered, takes the rank of the last ranked feature before it in
/// `previous`, so it lands between the same two builtin passes again, and
/// the ones that followed the same feature keep their order. The ranks are
/// read for `pipeline`'s shape, as the merge reads them for the pipeline it
/// merges into.
pub fn carry_over_features(
    pipeline: &mut RenderPipeline,
    previous: RenderPipeline,
    mut carry: impl FnMut(&str) -> bool,
) {
    let context = if baseline_is_pure_2d(&pipeline.feature_info()) {
        RendererContext::Renderer2D
    } else {
        RendererContext::Renderer3D
    };
    // Below every canonical rank, for the features before all of them.
    let mut rank = 0;
    for entry in previous.into_entries() {
        let id = entry.id();
        if let Some(own) = canonical_feature_rank_in_context(id, context) {
            rank = own;
        }
        if carry(id) {
            let info = pipeline.feature_info();
            let ids: Vec<&str> = info.iter().map(|f| f.id).collect();
            let index = canonical_insert_index_in_context(&ids, rank, context);
            pipeline.insert_entry(index, entry);
        }
    }
}

#[cfg(test)]
#[path = "../tests/config/merge/mod.rs"]
mod tests;
