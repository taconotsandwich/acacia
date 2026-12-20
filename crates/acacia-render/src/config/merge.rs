use crate::feature::AcaciaRenderFeatureInfo;
use crate::pipeline::FeatureEntry;
use crate::{AcaciaRenderFeature, AcaciaRenderer, CameraSourceKind};

use super::rendering_path::{authored_rendering_path, shape_for_rendering_path};
use super::validation::{is_2d_renderer_config, renderer_config_kind, validate_renderer_asset_type};
use super::{
    AcaciaRenderFeatureConfig, AcaciaRendererConfig, RenderConfigError, RenderFeatureConstructorRegistry,
    RenderFeatureDiagnostic,
};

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
    entry.settings = config.settings.clone();
    Ok(entry)
}

/// Whether `config` places its feature rather than leaving it where it is.
fn places(config: &AcaciaRenderFeatureConfig) -> bool {
    config.event.is_some() || config.order.is_some()
}

/// Whether `info` lists a feature `registry` describes as serving cameras of
/// `kind` alone.
fn hosts_only(
    info: &[AcaciaRenderFeatureInfo],
    registry: &RenderFeatureConstructorRegistry,
    kind: CameraSourceKind,
) -> bool {
    info.iter().any(|feature| {
        registry
            .descriptor(feature.id)
            .is_some_and(|descriptor| descriptor.kinds() == [kind])
    })
}

/// The camera kind a feature constructed for the live pipeline `info` lists
/// takes the form of: Camera2D when the pipeline hosts a feature serving
/// Camera2D alone and none serving Camera3D alone, as a 2D player's does;
/// Camera3D otherwise. The editor's combined viewport hosts a 2D renderer
/// beside the 3D chain, so its features take their mid-chain 3D form.
fn pipeline_kind(info: &[AcaciaRenderFeatureInfo], registry: &RenderFeatureConstructorRegistry) -> CameraSourceKind {
    if hosts_only(info, registry, CameraSourceKind::Camera2D) && !hosts_only(info, registry, CameraSourceKind::Camera3D)
    {
        CameraSourceKind::Camera2D
    } else {
        CameraSourceKind::Camera3D
    }
}

/// Validate that the live pipeline can host an authored 2D renderer: it
/// hosts a feature serving Camera2D alone. It need not be a 2D player's,
/// because the editor's combined viewport is a legitimate host. A 3D
/// renderer has no such check: the merge shapes the pipeline for the
/// rendering path it names.
fn validate_2d_host(
    config: &AcaciaRendererConfig,
    info: &[AcaciaRenderFeatureInfo],
    registry: &RenderFeatureConstructorRegistry,
) -> Result<(), RenderConfigError> {
    if !is_2d_renderer_config(config) || hosts_only(info, registry, CameraSourceKind::Camera2D) {
        return Ok(());
    }
    Err(RenderConfigError::MissingCamera2DHost)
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
/// construction through `registry`, the event each placed feature needs)
/// runs here, so a returned `Ok` guarantees the subsequent apply cannot fail
/// partway and corrupt the live pipeline. Author-first additive semantics:
///   * Plugin-registered features are preserved untouched -- never removed,
///     never placed again.
///   * An authored feature already present with a non-empty settings table:
///     rebuilt from those settings through `registry` and placed at its event
///     and order.
///   * An authored feature already present with an empty settings table: the
///     entry asserts participation, enablement and placement only, so the
///     plugin-built instance is kept (never reconstructed -- it carries
///     composition knowledge the registry constructor cannot see), placed
///     again when the entry names an event or order, and enabled per the
///     authored flag. `registry` is not consulted, so a plugin-only present
///     feature with no registered constructor still merges.
///   * An authored feature absent but registered: constructed and placed at
///     its event and order.
///   * An authored feature `registry` cannot construct, or one to place with
///     no event: loud error.
fn plan_authored_merge(
    config: &AcaciaRendererConfig,
    pipeline: &AcaciaRenderer,
    registry: &RenderFeatureConstructorRegistry,
) -> Result<Vec<MergeOp>, RenderConfigError> {
    validate_renderer_asset_type(config)?;
    let present = pipeline.feature_info();
    validate_2d_host(config, &present, registry)?;

    let mut ops = Vec::with_capacity(config.features.len());
    // The kind features are constructed for follows the LIVE pipeline, not
    // the authored asset's dimension: a kind-sensitive constructor (the
    // screen overlay among them) must target the chain the pipeline runs. In
    // a player the two always coincide.
    let kind = pipeline_kind(&present, registry);
    for feature_config in &config.features {
        let id = feature_config.id.as_str();
        let placed = present.iter().find(|info| info.id == id);

        // A present feature whose authored settings table is empty asserts
        // participation, enablement and placement only. Keep the plugin-built
        // instance rather than reconstructing it from defaults: the constructor
        // cannot see the composition-sensitive choices the plugin baked in (e.g.
        // a 2D-only sprites pass targeting the swapchain rather than the ldr
        // intermediate). `registry` is intentionally not consulted here.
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

        let feature = registry
            .construct(id, &feature_config.settings, kind)
            .map_err(|error| RenderConfigError::FeatureBuildFailed {
                source: Box::new(error),
            })?;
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
/// untouched. A present default the renderer's kind draws turns on or off
/// as the renderer names it or the feature it yields to
/// ([`RenderFeatureDescriptor::with_yields_to`](super::RenderFeatureDescriptor::with_yields_to)).
/// The pipeline is then shaped for the rendering path the renderer
/// names, or for none when it is a 2D renderer or names none (see
/// [`AcaciaRenderer::shape_for`]), whatever path it was shaped for before:
/// each feature the renderer turns on that the path draws without comes back
/// as one diagnostic, and the pipeline draws without it.
///
/// `registry` describes and constructs the features render packages
/// register. Planning validates every step before any mutation, so an
/// error leaves the pipeline untouched.
pub fn merge_pipeline_config_into(
    config: &AcaciaRendererConfig,
    pipeline: &mut AcaciaRenderer,
    registry: &RenderFeatureConstructorRegistry,
) -> Result<Vec<RenderFeatureDiagnostic>, RenderConfigError> {
    let path = authored_rendering_path(config)?;
    let ops = plan_authored_merge(config, pipeline, registry)?;
    apply_authored_merge(ops, pipeline);
    choose_defaults(config, pipeline, registry);
    let dropped = shape_for_rendering_path(config, path, pipeline);

    if let Err(errors) = pipeline.validate() {
        return Err(RenderConfigError::PipelineValidationFailed { errors });
    }

    Ok(dropped)
}

/// Turn each default `pipeline` holds that the kind of `config` draws on or
/// off as `config` chooses: a default the renderer does not name draws
/// unless the renderer names the feature it yields to, and that feature
/// draws only when the renderer names it. Applying a renderer again so
/// replaces the choice the renderer before it made.
fn choose_defaults(
    config: &AcaciaRendererConfig,
    pipeline: &mut AcaciaRenderer,
    registry: &RenderFeatureConstructorRegistry,
) {
    let kind = renderer_config_kind(config);
    let names = |id: &str| config.features.iter().any(|feature| feature.id == id);
    let defaults: Vec<(&'static str, &'static str)> = pipeline
        .feature_info()
        .iter()
        .filter_map(|feature| {
            let descriptor = registry.descriptor(feature.id)?;
            let alternative = descriptor.yields_to()?;
            descriptor.serves(kind).then_some((feature.id, alternative))
        })
        .collect();
    for (default, alternative) in defaults {
        if !names(default) {
            pipeline.set_feature_enabled(default, !names(alternative));
        }
        if !names(alternative) {
            pipeline.set_feature_enabled(alternative, false);
        }
    }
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
