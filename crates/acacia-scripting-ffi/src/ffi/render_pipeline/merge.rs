use acacia_render::{PipelineConfig, RenderFeature, RenderPipeline};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

use super::builder::{is_2d_renderer_config, validate_renderer_asset_type};
use super::builtin::{builtin_feature_with_context, BuiltinFeatureContext};

/// Authored 3D rendering paths that the additive merge understands. Mirrors the
/// managed `AcaciaRenderer3DPath` enum.
const RENDERING_PATH_FORWARD: i64 = 0;
const RENDERING_PATH_FORWARD_PLUS: i64 = 1;
const RENDERING_PATH_DEFERRED: i64 = 2;

/// Canonical pipeline ordering rank for a builtin feature id. Lower ranks sort
/// earlier. Derived from the same ordering knowledge `validate_initial_arp_order`
/// encodes (shadow/lighting before opaque; opaque before skybox/transparent;
/// bloom and the other post-process passes before tonemap; tonemap before the
/// UI passes; UI before composite). Plugin-defined ids that are not authorable
/// (`acacia::*_gpu_cull`, `acacia::terrain_*`) are intentionally absent: the
/// merge never inserts them, it only preserves the ones the plugins placed.
///
/// Returns `None` for ids with no canonical home, which makes an *insert* of
/// such an id a loud error rather than a silent append.
pub(super) fn canonical_feature_rank(id: &str) -> Option<u32> {
    let rank = match id {
        "acacia::shadow_csm" => 10,
        "acacia::forward_plus_lighting" => 20,
        "acacia::gbuffer" => 30,
        "acacia::deferred_lighting" => 40,
        "acacia::decals" => 50,
        "acacia::ssao" => 60,
        "acacia::opaque_unlit" => 70,
        "acacia::skybox" => 80,
        "acacia::transparent" => 90,
        "acacia::depth_copy" => 100,
        "acacia::ssr" => 110,
        "acacia::volumetric" => 120,
        "acacia::bloom" => 130,
        "acacia::color_grading" => 140,
        "acacia::tonemap" => 150,
        "acacia::anti_aliasing" => 160,
        "acacia::render2d" => 165,
        "acacia::ui_world_space" => 170,
        "acacia::ui_screen_camera" => 180,
        "acacia::ui_overlay" => 190,
        "acacia::composite" => 200,
        _ => return None,
    };
    Some(rank)
}

fn canonical_2d_feature_rank(id: &str) -> Option<u32> {
    let rank = match id {
        "acacia::render2d" => 100,
        "acacia::ui_world_space" => 120,
        "acacia::ui_screen_camera" => 130,
        "acacia::composite" => 150,
        "acacia::ui_overlay" => 160,
        _ => return None,
    };
    Some(rank)
}

fn canonical_feature_rank_in_context(id: &str, context: BuiltinFeatureContext) -> Option<u32> {
    match context {
        BuiltinFeatureContext::Standard => canonical_feature_rank(id),
        BuiltinFeatureContext::Renderer2D => {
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
pub(super) fn canonical_insert_index(existing_ids: &[&str], new_rank: u32) -> usize {
    canonical_insert_index_in_context(existing_ids, new_rank, BuiltinFeatureContext::Standard)
}

fn canonical_insert_index_in_context(
    existing_ids: &[&str],
    new_rank: u32,
    context: BuiltinFeatureContext,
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

fn canonical_replacement_index_in_context(
    existing_ids: &[&str],
    previous_index: usize,
    new_rank: u32,
    context: BuiltinFeatureContext,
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

/// Validate the authored `rendering_path` against the plugin-assembled baseline.
///
/// The runtime pipeline is always the deferred(+unlit) shape the plugins build;
/// `rendering_path` selection is not yet wired to actually reshape it. So any
/// authored path other than Deferred is a loud, visible mismatch rather than a
/// silent ignore.
fn validate_rendering_path(
    config: &PipelineConfig,
    pipeline: &RenderPipeline,
) -> Result<(), String> {
    if is_2d_renderer_config(config) {
        let info = pipeline.feature_info();
        let baseline_is_2d = info.iter().any(|f| f.id == "acacia::render2d")
            && !info.iter().any(|f| f.id == "acacia::opaque_unlit")
            && !info.iter().any(|f| f.id == "acacia::gbuffer");
        return if baseline_is_2d {
            Ok(())
        } else {
            Err(
                "authored AcaciaRenderer2DAsset does not match the plugin-assembled baseline; \
                 the live pipeline is not a 2D renderer"
                    .to_string(),
            )
        };
    }

    let rendering_path = config.rendering_path;
    let Some(path) = rendering_path else {
        return Ok(());
    };

    let info = pipeline.feature_info();
    let baseline_is_deferred = info.iter().any(|f| f.id == "acacia::gbuffer")
        && info.iter().any(|f| f.id == "acacia::deferred_lighting");
    let baseline_is_2d = info.iter().any(|f| f.id == "acacia::render2d")
        && !info.iter().any(|f| f.id == "acacia::opaque_unlit")
        && !baseline_is_deferred;
    let baseline_label = if baseline_is_deferred {
        "deferred"
    } else if baseline_is_2d {
        "forward2d"
    } else {
        "forward"
    };

    let path_matches = match path {
        RENDERING_PATH_DEFERRED => baseline_is_deferred,
        RENDERING_PATH_FORWARD | RENDERING_PATH_FORWARD_PLUS => {
            !baseline_is_deferred && !baseline_is_2d
        }
        _ => false,
    };

    if path_matches {
        Ok(())
    } else {
        let path_label = match path {
            RENDERING_PATH_FORWARD => "Forward".to_string(),
            RENDERING_PATH_FORWARD_PLUS => "ForwardPlus".to_string(),
            RENDERING_PATH_DEFERRED => "Deferred".to_string(),
            other => format!("rendering_path={other}"),
        };
        Err(format!(
            "authored renderer rendering_path '{path_label}' does not match the plugin-assembled \
             baseline ('{baseline_label}'); rendering-path selection is not yet wired, so the \
             baseline shape cannot be reselected. Set the renderer asset's rendering_path to match \
             the baseline."
        ))
    }
}

/// One resolved merge step, fully validated before any mutation occurs.
enum MergeOp {
    /// Replace the feature already present at `id` (authored config wins).
    Replace {
        id: String,
        feature: Box<dyn RenderFeature>,
        enabled: bool,
        rank: Option<u32>,
        context: BuiltinFeatureContext,
    },
    /// Insert an absent feature; its index is recomputed at apply time against
    /// the by-then-current pipeline so earlier inserts shift it correctly.
    Insert {
        id: String,
        feature: Box<dyn RenderFeature>,
        enabled: bool,
        rank: u32,
        context: BuiltinFeatureContext,
    },
}

/// Resolve the authored config into an ordered list of merge operations without
/// touching the pipeline. Every fallible step (rendering-path validation,
/// builtin-factory construction, canonical-position lookup) runs here, so a
/// returned `Ok` guarantees the subsequent apply cannot fail partway and corrupt
/// the live pipeline. Author-first additive semantics:
///   * Plugin-registered features are preserved untouched -- never removed,
///     never reordered relative to each other.
///   * An authored feature already present: rebuilt from the authored settings
///     via the builtin factory and reinserted at its canonical position when
///     the feature has one.
///   * An authored feature absent but known to the factory and with a canonical
///     position: constructed and inserted there.
///   * An authored feature id the factory does not know, or with no canonical
///     home: loud error.
///   * `rendering_path` mismatch with the baseline: loud error.
fn plan_authored_merge(
    config: &PipelineConfig,
    pipeline: &RenderPipeline,
) -> Result<Vec<MergeOp>, String> {
    validate_renderer_asset_type(config)?;
    validate_rendering_path(config, pipeline)?;

    let present_ids: Vec<String> = pipeline
        .feature_info()
        .iter()
        .map(|f| f.id.to_string())
        .collect();

    let mut ops = Vec::with_capacity(config.features.len());
    let builtin_context = if is_2d_renderer_config(config) {
        BuiltinFeatureContext::Renderer2D
    } else {
        BuiltinFeatureContext::Standard
    };
    for feature_config in &config.features {
        let id = feature_config.id.as_str();
        let feature = builtin_feature_with_context(id, &feature_config.settings, builtin_context)
            .map_err(|err| {
            format!("authored renderer references {err}; it cannot be merged into the pipeline")
        })?;
        let rank = canonical_feature_rank_in_context(id, builtin_context);

        if present_ids.iter().any(|existing| existing == id) {
            ops.push(MergeOp::Replace {
                id: id.to_string(),
                feature,
                enabled: feature_config.enabled,
                rank,
                context: builtin_context,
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
                context: builtin_context,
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

/// Plan, apply, and re-validate the additive merge. Returns an error (leaving
/// the pipeline untouched) if planning or post-merge validation fails.
fn merge_authored_config_into_pipeline(
    config: &PipelineConfig,
    pipeline: &mut RenderPipeline,
) -> Result<(), String> {
    let ops = plan_authored_merge(config, pipeline)?;
    apply_authored_merge(ops, pipeline);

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

    Ok(())
}

/// Merge an authored renderer config additively into the live render pipeline.
///
/// Unlike `acacia_render_pipeline_apply_config`, which replaces the pipeline
/// wholesale from scratch, this preserves the plugin-assembled baseline and
/// layers the authored renderer asset's features on top: authored configuration
/// wins for features already present, absent-but-known features are inserted at
/// their canonical position, and unknown ids or a `rendering_path` that does not
/// match the baseline are loud errors. Used by the startup merge so an authored
/// post-process feature (e.g. bloom) reaches the live pipeline without dropping
/// the plugin-defined GPU-cull/terrain passes the full replace cannot rebuild.
///
/// # Safety
///
/// `config_ptr` must point to `config_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config_additive(
    config_ptr: *const u8,
    config_len: i32,
) -> StatusCode {
    if config_ptr.is_null() || config_len < 0 {
        set_last_error("invalid render pipeline config pointer or length");
        return StatusCode::InvalidArgument;
    }

    let config_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(config_ptr, config_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("render pipeline config is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let config = match PipelineConfig::from_toml(config_str) {
        Ok(config) => config,
        Err(err) => {
            set_last_error(&format!("invalid render pipeline config: {err}"));
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let Some(pipeline) = world.get_resource_mut::<RenderPipeline>() else {
            set_last_error("no RenderPipeline resource present to merge into");
            return StatusCode::InternalError;
        };
        // The merge plans (and validates) every step before mutating, so a
        // planning error leaves the plugin-assembled baseline untouched.
        match merge_authored_config_into_pipeline(&config, pipeline) {
            Ok(()) => StatusCode::Ok,
            Err(err) => {
                set_last_error(&err);
                StatusCode::InvalidArgument
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
