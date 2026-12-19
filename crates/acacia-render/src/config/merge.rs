use acacia_binary::Table;

use crate::feature::AcaciaRenderFeatureInfo;
use crate::pipeline::FeatureEntry;
use crate::{AcaciaRenderFeature, AcaciaRenderer, CameraSourceKind};

use super::rendering_path::{authored_rendering_path, shape_for_rendering_path};
use super::validation::{is_2d_renderer_config, validate_renderer_asset_type};
use super::{AcaciaRenderFeatureConfig, AcaciaRendererConfig, RenderConfigError, RenderFeatureDiagnostic};

/// Add `feature` to `pipeline` as `config` authors it: enabled as it says, at
/// the event and order it names, each defaulting to the feature's own.
/// Errors, leaving `pipeline` as it was, when neither names an event.
pub fn add_configured_feature(
    pipeline: &mut AcaciaRenderer,
    feature: Box<dyn AcaciaRenderFeature>,
    config: &AcaciaRenderFeatureConfig,
) -> Result<(), RenderConfigError> {
    let entry = configured_entry(FeatureEntry::new(feature, config.enabled), config)?;
    pipeline.place(entry);
    Ok(())
}

/// `entry` at the event and order `config` names, each defaulting to the
/// entry's own, or the error that it has no event.
fn configured_entry(
    mut entry: FeatureEntry,
    config: &AcaciaRenderFeatureConfig,
) -> Result<FeatureEntry, RenderConfigError> {
    let event = config.event.or(entry.event);
    if event.is_none() {
        return Err(RenderConfigError::MissingFeatureEvent { id: config.id.clone() });
    }
    entry.event = event;
    entry.order = config.order.unwrap_or(entry.order);
    Ok(entry)
}

/// Whether `config` places its feature rather than leaving it where it is.
fn places(config: &AcaciaRenderFeatureConfig) -> bool {
    config.event.is_some() || config.order.is_some()
}

/// True when the live pipeline is a *pure* 2D player shape: it hosts
/// `acacia::sprites` and neither of the 3D `acacia::opaque` /
/// `acacia::gbuffer` passes. This is a player-boot property, not a merge
/// precondition -- the editor's combined 2D+3D viewport hosts a 2D renderer
/// alongside the 3D chain without being pure 2D. The additive merge derives its
/// construction context from this predicate (a pure-2D baseline builds
/// swapchain-targeting variants; any other baseline builds the mid-chain "ldr"
/// variants).
fn baseline_is_pure_2d(info: &[AcaciaRenderFeatureInfo]) -> bool {
    info.iter().any(|f| f.id == "acacia::sprites")
        && !info.iter().any(|f| f.id == "acacia::opaque")
        && !info.iter().any(|f| f.id == "acacia::gbuffer")
}

/// Validate that the live pipeline can host an authored 2D renderer.
///
/// The only invariant the additive merge requires of it is that the live
/// pipeline hosts `acacia::sprites`: the baseline need not be a pure 2D player
/// shape, because a combined editor viewport pipeline is a legitimate host. A
/// 3D renderer has no such check: the merge shapes the pipeline for the
/// rendering path it names.
fn validate_sprites_host(config: &AcaciaRendererConfig, pipeline: &AcaciaRenderer) -> Result<(), RenderConfigError> {
    if !is_2d_renderer_config(config) || pipeline.has_feature("acacia::sprites") {
        return Ok(());
    }
    Err(RenderConfigError::MissingSpritesHost)
}

/// One resolved merge step, fully validated before any mutation occurs.
enum MergeOp {
    /// Keep the feature already present at `id`. The authored entry has an empty
    /// settings table, so it asserts participation, enablement and placement
    /// only -- not configuration. The plugin-built instance (which embodies
    /// composition knowledge the registry constructor cannot see) is kept,
    /// placed again when the entry names an event or order, and enabled per
    /// the authored flag. No feature is constructed for this op.
    Keep { config: AcaciaRenderFeatureConfig },
    /// Replace the feature already present at the entry's id (authored config
    /// wins).
    Replace { entry: FeatureEntry },
    /// Add an absent feature at its event and order.
    Insert { entry: FeatureEntry },
}

/// Resolve the authored config into an ordered list of merge operations without
/// touching the pipeline. Every fallible step (the 2D host check, feature
/// construction via `build_feature`, the event each placed feature needs)
/// runs here, so a returned `Ok` guarantees the subsequent apply cannot fail
/// partway and corrupt the live pipeline. Author-first additive semantics:
///   * Plugin-registered features are preserved untouched -- never removed,
///     never placed again.
///   * An authored feature already present with a non-empty settings table:
///     rebuilt from those settings via `build_feature` and placed at its event
///     and order.
///   * An authored feature already present with an empty settings table: the
///     entry asserts participation, enablement and placement only, so the
///     plugin-built instance is kept (never reconstructed -- it carries
///     composition knowledge the registry constructor cannot see), placed
///     again when the entry names an event or order, and enabled per the
///     authored flag. `build_feature` is not consulted, so a plugin-only
///     present feature with no registered constructor still merges.
///   * An authored feature absent but known to `build_feature`: constructed
///     and placed at its event and order.
///   * An authored feature id `build_feature` rejects, or one to place with
///     no event: loud error.
fn plan_authored_merge<F>(
    config: &AcaciaRendererConfig,
    pipeline: &AcaciaRenderer,
    mut build_feature: F,
) -> Result<Vec<MergeOp>, RenderConfigError>
where
    F: FnMut(
        &str,
        &Table,
        CameraSourceKind,
    ) -> Result<Box<dyn AcaciaRenderFeature>, Box<dyn std::error::Error + Send + Sync>>,
{
    validate_renderer_asset_type(config)?;
    validate_sprites_host(config, pipeline)?;

    let present = pipeline.feature_info();

    let mut ops = Vec::with_capacity(config.features.len());
    // Derive the construction context from the LIVE pipeline's shape, not the
    // authored asset's dimension. A context-sensitive constructor (e.g.
    // `acacia::ui_overlay`) must target the chain the pipeline actually runs: a
    // pure-2D baseline builds swapchain-targeting variants, while any other
    // baseline -- including the editor's combined 2D+3D viewport, where composite
    // runs last -- builds the mid-chain "ldr" variants that validate before it.
    // In real players the config dimension and pipeline shape always coincide, so
    // this matches `renderer_context(config)` there.
    let context = if baseline_is_pure_2d(&present) {
        CameraSourceKind::Camera2D
    } else {
        CameraSourceKind::Camera3D
    };
    for feature_config in &config.features {
        let id = feature_config.id.as_str();
        let placed = present.iter().find(|info| info.id == id);

        // A present feature whose authored settings table is empty asserts
        // participation, enablement and placement only. Keep the plugin-built
        // instance rather than reconstructing it from defaults: the constructor
        // cannot see the composition-sensitive choices the plugin baked in (e.g.
        // a 2D-only sprites pass targeting the swapchain rather than the ldr
        // intermediate). `build_feature` is intentionally not consulted here.
        if let Some(placed) = placed
            && feature_config.settings.is_empty()
        {
            if places(feature_config) && feature_config.event.or(placed.event).is_none() {
                return Err(RenderConfigError::MissingFeatureEvent { id: id.to_owned() });
            }
            ops.push(MergeOp::Keep {
                config: feature_config.clone(),
            });
            continue;
        }

        let feature = build_feature(id, &feature_config.settings, context)
            .map_err(|source| RenderConfigError::FeatureBuildFailed { source })?;
        let entry = configured_entry(FeatureEntry::new(feature, feature_config.enabled), feature_config)?;
        ops.push(match placed {
            Some(_) => MergeOp::Replace { entry },
            None => MergeOp::Insert { entry },
        });
    }

    Ok(ops)
}

/// Apply pre-validated merge operations to the live pipeline. Infallible by
/// construction: every operation was resolved by [`plan_authored_merge`].
fn apply_authored_merge(ops: Vec<MergeOp>, pipeline: &mut AcaciaRenderer) {
    for op in ops {
        match op {
            MergeOp::Keep { config } => {
                if places(&config) {
                    let entry = pipeline
                        .take(&config.id)
                        .expect("planned Keep target must still be present");
                    let entry = configured_entry(entry, &config).expect("planned Keep has an event");
                    pipeline.place(entry);
                }
                pipeline.set_feature_enabled(&config.id, config.enabled);
            }
            MergeOp::Replace { entry } => {
                pipeline
                    .take(entry.id())
                    .expect("planned Replace target must still be present");
                pipeline.place(entry);
            }
            MergeOp::Insert { entry } => pipeline.place(entry),
        }
    }
}

/// Merge an authored (compiled) renderer config additively into a live render
/// pipeline. This is the single pipeline-composition authority for the additive
/// startup/editor path.
///
/// Unlike a wholesale replace, this preserves the plugin-assembled baseline and
/// layers the authored renderer asset's features on top: authored configuration
/// wins for features already present, absent-but-known features are added at
/// their event and order, and unknown ids are loud errors. The plugin-defined
/// GPU-cull/terrain passes a full replace cannot rebuild are carried through
/// untouched. The pipeline is then shaped for the rendering path the renderer
/// names, or for none when it is a 2D renderer or names none (see
/// [`AcaciaRenderer::shape_for`]), whatever path it was shaped for before:
/// each feature the renderer turns on that the path draws without comes back
/// as one diagnostic, and the pipeline draws without it.
///
/// `build_feature` constructs the concrete [`AcaciaRenderFeature`] for an authored
/// feature id. It is injected because the concrete features live in crates that
/// depend on this one (`acacia-material`, `acacia-post`, ...), so they cannot be
/// referenced here directly. Planning validates every step before any mutation,
/// so an error leaves the pipeline untouched.
pub fn merge_pipeline_config_into<F>(
    config: &AcaciaRendererConfig,
    pipeline: &mut AcaciaRenderer,
    build_feature: F,
) -> Result<Vec<RenderFeatureDiagnostic>, RenderConfigError>
where
    F: FnMut(
        &str,
        &Table,
        CameraSourceKind,
    ) -> Result<Box<dyn AcaciaRenderFeature>, Box<dyn std::error::Error + Send + Sync>>,
{
    let path = authored_rendering_path(config)?;
    let ops = plan_authored_merge(config, pipeline, build_feature)?;
    apply_authored_merge(ops, pipeline);
    if !is_2d_renderer_config(config) && pipeline.has_feature("acacia::temporal_anti_aliasing") {
        let temporal_authored = config
            .features
            .iter()
            .any(|feature| feature.id == "acacia::temporal_anti_aliasing");
        let screen_authored = config
            .features
            .iter()
            .any(|feature| feature.id == "acacia::anti_aliasing");
        // Applying a renderer again replaces its AA choice, including a
        // return from explicit screen AA to the available temporal default.
        if !temporal_authored {
            pipeline.set_feature_enabled("acacia::temporal_anti_aliasing", !screen_authored);
        }
        if !screen_authored {
            pipeline.set_feature_enabled("acacia::anti_aliasing", false);
        }
    }
    let dropped = shape_for_rendering_path(config, path, pipeline);

    if let Err(errors) = pipeline.validate() {
        return Err(RenderConfigError::PipelineValidationFailed { errors });
    }

    Ok(dropped)
}

/// Carry the features of `previous` that `carry` accepts, each with its
/// enabled state, event and order, into `pipeline`, which a wholesale
/// replace built in its place. Each lands at its event and order among the
/// features already there.
pub fn carry_over_features(
    pipeline: &mut AcaciaRenderer,
    previous: AcaciaRenderer,
    mut carry: impl FnMut(&str) -> bool,
) {
    for entry in previous.into_entries() {
        if carry(entry.id()) {
            pipeline.place(entry);
        }
    }
}

#[cfg(test)]
#[path = "../tests/config/merge/mod.rs"]
mod tests;
