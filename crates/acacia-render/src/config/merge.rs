use acacia_binary::Table;

use crate::feature::FeatureInfo;
use crate::{RenderFeature, RenderPipeline};

use super::validation::{is_2d_renderer_config, validate_renderer_asset_type};
use super::{PipelineConfig, RendererContext};

/// Authored 3D rendering paths that the additive merge understands. Mirrors the
/// managed `AcaciaRenderer3DPath` enum.
const RENDERING_PATH_FORWARD: i64 = 0;
const RENDERING_PATH_FORWARD_PLUS: i64 = 1;
const RENDERING_PATH_DEFERRED: i64 = 2;

/// Canonical pipeline ordering rank for a builtin feature id. Lower ranks sort
/// earlier. Derived from the same ordering knowledge `validate_authored_pipeline_order`
/// encodes (shadow/lighting before opaque; opaque before skybox/transparent;
/// bloom and the other post-process passes before tonemap; tonemap before the
/// UI passes; UI before composite). Plugin-defined ids that are not authorable
/// (`acacia::*_gpu_cull`, `acacia::terrain_*`) are intentionally absent: the
/// merge never inserts them, it only preserves the ones the plugins placed.
///
/// Returns `None` for ids with no canonical home, which makes an *insert* of
/// such an id a loud error rather than a silent append.
pub(crate) fn canonical_feature_rank(id: &str) -> Option<u32> {
    let rank = match id {
        "acacia::shadow_csm" => 10,
        "acacia::forward_plus_lighting" => 20,
        "acacia::gbuffer" => 30,
        "acacia::depth_copy" => 40,
        "acacia::decals" => 50,
        "acacia::ssao" => 60,
        "acacia::deferred_lighting" => 70,
        "acacia::opaque_unlit" => 80,
        "acacia::skybox" => 90,
        "acacia::transparent" => 100,
        "acacia::ssr" => 110,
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

fn canonical_feature_rank_in_context(id: &str, context: RendererContext) -> Option<u32> {
    match context {
        RendererContext::Standard => canonical_feature_rank(id),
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
    canonical_insert_index_in_context(existing_ids, new_rank, RendererContext::Standard)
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
/// `acacia::render2d` and neither of the 3D `acacia::opaque_unlit` /
/// `acacia::gbuffer` passes. This is a player-boot property, not a merge
/// precondition -- the editor's combined 2D+3D viewport hosts a 2D renderer
/// alongside the 3D chain without being pure 2D. The additive merge derives its
/// construction context from this predicate (a pure-2D baseline builds
/// swapchain-targeting variants; any other baseline builds the mid-chain "ldr"
/// variants), and the 3D arm of [`validate_rendering_path`] uses it only to
/// label a mismatch.
fn baseline_is_pure_2d(info: &[FeatureInfo]) -> bool {
    info.iter().any(|f| f.id == "acacia::render2d")
        && !info.iter().any(|f| f.id == "acacia::opaque_unlit")
        && !info.iter().any(|f| f.id == "acacia::gbuffer")
}

/// Validate the authored `rendering_path` against the plugin-assembled baseline.
///
/// For a 2D renderer config the only invariant the additive merge requires is
/// that the live pipeline hosts `acacia::render2d`: the baseline need not be a
/// pure 2D player shape, because a combined editor viewport pipeline is a
/// legitimate host. For a 3D renderer config the runtime pipeline is always the
/// deferred(+unlit) shape the plugins build and `rendering_path` selection is not
/// yet wired to actually reshape it, so any authored path other than the
/// baseline's is a loud, visible mismatch rather than a silent ignore.
fn validate_rendering_path(
    config: &PipelineConfig,
    pipeline: &RenderPipeline,
) -> Result<(), String> {
    let info = pipeline.feature_info();
    if is_2d_renderer_config(config) {
        return if info.iter().any(|f| f.id == "acacia::render2d") {
            Ok(())
        } else {
            Err(
                "authored AcaciaRenderer2DAsset does not match the plugin-assembled baseline; \
                 the live pipeline does not host acacia::render2d"
                    .to_string(),
            )
        };
    }

    let rendering_path = config.rendering_path;
    let Some(path) = rendering_path else {
        return Ok(());
    };

    let baseline_is_deferred = info.iter().any(|f| f.id == "acacia::gbuffer")
        && info.iter().any(|f| f.id == "acacia::deferred_lighting");
    let baseline_is_2d = baseline_is_pure_2d(&info);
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
/// touching the pipeline. Every fallible step (rendering-path validation,
/// feature construction via `build_feature`, canonical-position lookup) runs
/// here, so a returned `Ok` guarantees the subsequent apply cannot fail partway
/// and corrupt the live pipeline. Author-first additive semantics:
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
///   * `rendering_path` mismatch with the baseline: loud error.
fn plan_authored_merge<F>(
    config: &PipelineConfig,
    pipeline: &RenderPipeline,
    mut build_feature: F,
) -> Result<Vec<MergeOp>, String>
where
    F: FnMut(&str, &Table, RendererContext) -> Result<Box<dyn RenderFeature>, String>,
{
    validate_renderer_asset_type(config)?;
    validate_rendering_path(config, pipeline)?;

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
        RendererContext::Standard
    };
    for feature_config in &config.features {
        let id = feature_config.id.as_str();
        let rank = canonical_feature_rank_in_context(id, context);
        let present = present_ids.iter().any(|existing| existing == id);

        // A present feature whose authored settings table is empty asserts
        // participation, enablement, and order only. Keep the plugin-built
        // instance rather than reconstructing it from defaults: the constructor
        // cannot see the composition-sensitive choices the plugin baked in (e.g.
        // a 2D-only render2d targeting the swapchain rather than the ldr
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
                    .feature_info()
                    .iter()
                    .position(|f| f.id == id)
                    .expect("planned Keep target must still be present");
                // Reuse the plugin-built instance instead of reconstructing it,
                // but reposition it with the same canonical math a Replace uses.
                let feature = pipeline
                    .take_feature(&id)
                    .expect("planned Keep target must still be present");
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
/// their canonical position, and unknown ids or a `rendering_path` that does not
/// match the baseline are loud errors. The plugin-defined GPU-cull/terrain passes
/// a full replace cannot rebuild are carried through untouched.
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
) -> Result<(), String>
where
    F: FnMut(&str, &Table, RendererContext) -> Result<Box<dyn RenderFeature>, String>,
{
    let ops = plan_authored_merge(config, pipeline, build_feature)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_binary::Value;
    use acacia_ecs::World;

    /// Stub feature whose `name()` reports a caller-set tag, so tests can tell a
    /// kept plugin-built instance ("baseline") from a reconstructed one
    /// ("rebuilt") through `feature_info`.
    struct TaggedFeature {
        id: &'static str,
        tag: &'static str,
    }

    impl RenderFeature for TaggedFeature {
        fn id(&self) -> &'static str {
            self.id
        }
        fn name(&self) -> &str {
            self.tag
        }
        fn build(&self, _graph: &mut crate::RenderGraph, _world: &World) {}
    }

    fn config(asset_type: &str, features: Vec<(&str, bool, Table)>) -> PipelineConfig {
        PipelineConfig {
            asset_type: Some(asset_type.to_string()),
            rendering_path: None,
            render_target: crate::RenderTargetConfig::default(),
            features: features
                .into_iter()
                .map(|(id, enabled, settings)| crate::FeatureConfig {
                    id: id.to_string(),
                    enabled,
                    settings,
                })
                .collect(),
        }
    }

    #[test]
    fn keep_repositions_present_feature_after_composite_without_constructing() {
        // 2D context: an authored ui_overlay with empty settings is kept, not
        // rebuilt, and repositioned to its canonical home after composite --
        // exactly where a Replace would land it. build_feature must never run.
        let mut pipeline = RenderPipeline::new();
        for id in [
            "acacia::render2d",
            "acacia::ui_overlay",
            "acacia::composite",
        ] {
            pipeline.add_feature(Box::new(TaggedFeature {
                id,
                tag: "baseline",
            }));
        }

        let config = config(
            "AcaciaRenderer2DAsset",
            vec![("acacia::ui_overlay", true, Table::new())],
        );

        merge_pipeline_config_into(&config, &mut pipeline, |_id, _settings, _context| {
            panic!("Keep must not construct a feature");
        })
        .expect("settings-less keep merges");

        let info = pipeline.feature_info();
        let ids: Vec<&str> = info.iter().map(|f| f.id).collect();
        assert_eq!(
            ids,
            vec![
                "acacia::render2d",
                "acacia::composite",
                "acacia::ui_overlay"
            ]
        );
        let overlay = info
            .iter()
            .find(|f| f.id == "acacia::ui_overlay")
            .expect("overlay present");
        assert_eq!(
            overlay.name, "baseline",
            "kept instance must not be rebuilt"
        );
    }

    #[test]
    fn non_empty_settings_reconstruct_present_feature() {
        // A present feature authored with a non-empty settings table keeps
        // today's behavior: reconstructed via build_feature, replacing the
        // baseline instance in place.
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TaggedFeature {
            id: "acacia::tonemap",
            tag: "baseline",
        }));

        let mut settings = Table::new();
        settings.insert("exposure".to_string(), Value::Integer(1));
        let config = config(
            "AcaciaRenderer3DAsset",
            vec![("acacia::tonemap", true, settings)],
        );

        merge_pipeline_config_into(&config, &mut pipeline, |_id, _settings, _context| {
            Ok(Box::new(TaggedFeature {
                id: "acacia::tonemap",
                tag: "rebuilt",
            }))
        })
        .expect("non-empty settings merge");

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
        let mut pipeline = RenderPipeline::new();
        for id in ["acacia::render2d", "acacia::ui_overlay"] {
            pipeline.add_feature(Box::new(TaggedFeature {
                id,
                tag: "baseline",
            }));
        }

        let config = config(
            "AcaciaRenderer2DAsset",
            vec![
                ("acacia::render2d", true, Table::new()),
                ("acacia::ui_overlay", true, Table::new()),
            ],
        );

        merge_pipeline_config_into(&config, &mut pipeline, |id, _settings, _context| {
            Err(format!("no constructor registered for \"{id}\""))
        })
        .expect("empty-settings keep merges without a constructor");

        let ids: Vec<&str> = pipeline.feature_info().iter().map(|f| f.id).collect();
        assert_eq!(ids, vec!["acacia::render2d", "acacia::ui_overlay"]);
    }

    #[test]
    fn canonical_insert_index_skips_unknown_anchors() {
        // bloom (rank 130) inserts before tonemap (150), after an unknown
        // plugin-only id that must not pull the insertion earlier.
        let existing = [
            "acacia::opaque_unlit",
            "acacia::lit_gpu_cull",
            "acacia::tonemap",
        ];
        let rank = canonical_feature_rank("acacia::bloom").unwrap();
        assert_eq!(canonical_insert_index(&existing, rank), 2);
    }

    #[test]
    fn canonical_2d_context_prefers_2d_ranks() {
        // In the 2D context composite (150) sorts before ui_overlay (160),
        // the inverse of the 3D ordering.
        let existing = ["acacia::render2d", "acacia::ui_overlay"];
        let composite_rank =
            canonical_feature_rank_in_context("acacia::composite", RendererContext::Renderer2D)
                .unwrap();
        assert_eq!(
            canonical_insert_index_in_context(
                &existing,
                composite_rank,
                RendererContext::Renderer2D,
            ),
            1
        );
    }
}
