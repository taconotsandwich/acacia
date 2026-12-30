//! Assembling the renderers every camera draws with, from what the plugins
//! registered and the renderers a project baked.

use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::RendererManifest;
use acacia_rhi::{GraphicsCapabilities, GraphicsFeatures};

use crate::pipeline::AssemblyBaseline;
use crate::settings::{AcaciaRenderPipelineAsset, AcaciaRenderQualityLevel};
use crate::{AcaciaRenderer, CameraRenderers, CameraSourceKind, RenderTargetSettings};

use super::registry::merge_with;
use super::{
    AcaciaRendererConfig, RenderConfigError, RenderFeatureConstructorRegistry, RenderFeatureDiagnostic,
    render_target_settings_from_config, renderer_config_kind,
};

/// Every camera kind, in the order assembly composes them.
const KINDS: [CameraSourceKind; 2] = [CameraSourceKind::Camera3D, CameraSourceKind::Camera2D];

/// One renderer of the manifest, decoded.
struct Baked {
    id: AssetId,
    kind: CameraSourceKind,
    config: AcaciaRendererConfig,
}

/// Assemble the renderers of every camera kind from what the plugins
/// registered and the renderers `manifest` bakes, and return what each
/// renderer draws without.
///
/// A kind with a renderer of its own, from
/// [`CameraRenderers::insert_kind`], draws with it; every other kind draws
/// with the live [`AcaciaRenderer`]. The live renderer belongs to the first
/// of those kinds, Camera3D then Camera2D, that the manifest has a renderer
/// of, and the renderers of any other kind drawing with it are left out.
/// A kind's default is the one of the manifest's defaults whose payload is
/// of that kind. For each kind, every baked renderer of it but its default
/// composes onto
/// a copy of the kind's renderer as the plugins built it, for the cameras
/// that name it, and its default merges into that renderer in place. Each
/// kind's [settings hooks](CameraRenderers::register_kind_settings) then
/// apply its default. A renderer drops each feature the graphics device
/// cannot draw, and its slots are validated again.
///
/// The renderers are assembled at a quality level of the manifest: the one
/// set with [`CameraRenderers::set_quality_level`], else, selecting
/// automatically, the last whose minimum features the device has, where an
/// unknown device has them all. With no such level they draw with the
/// render pipeline settings' own. A level's defaults replace those of their kinds, and a camera that names
/// a renderer the level substitutes draws with the substitute, as does a
/// default it substitutes. At a level, or on leaving one, the render target
/// settings become the [`AcaciaRenderPipelineAsset`]'s at that level. A
/// manifest without levels leaves the render target settings as they are.
///
/// A second call composes again from the renderers as the plugins built
/// them, so changes made to the renderers since the first call are
/// replaced. A registration after the first call is logged as
/// [`RenderConfigError::RegisteredAfterAssembly`]. On an error the renderers
/// are left as they were.
pub fn assemble_renderers(
    world: &mut World,
    manifest: &RendererManifest,
) -> Result<Vec<RenderFeatureDiagnostic>, RenderConfigError> {
    let capabilities = device_capabilities(world);
    assemble_on(world, manifest, capabilities.as_ref())
}

/// Assemble the renderers from what the plugins registered, with no baked
/// renderers.
pub fn assemble_default_renderers(world: &mut World) -> Result<Vec<RenderFeatureDiagnostic>, RenderConfigError> {
    assemble_renderers(world, &RendererManifest::default())
}

/// What the graphics device of `world` can do, when it has one.
fn device_capabilities(world: &World) -> Option<GraphicsCapabilities> {
    world
        .get_resource::<acacia_gpu::GpuDevice>()
        .map(|gpu| gpu.capabilities().clone())
}

/// [`assemble_renderers`] on a device with `capabilities`, or with none
/// known.
pub(crate) fn assemble_on(
    world: &mut World,
    manifest: &RendererManifest,
    capabilities: Option<&GraphicsCapabilities>,
) -> Result<Vec<RenderFeatureDiagnostic>, RenderConfigError> {
    let baked = manifest
        .renderers
        .iter()
        .map(|renderer| {
            let config = AcaciaRendererConfig::from_binary(&renderer.pipeline)?;
            Ok(Baked {
                id: renderer.id,
                kind: renderer_config_kind(&config),
                config,
            })
        })
        .collect::<Result<Vec<_>, RenderConfigError>>()?;
    let baseline = {
        let renderers = world.get_resource::<CameraRenderers>();
        match renderers.as_deref().and_then(CameraRenderers::baseline) {
            Some(baseline) => baseline.clone(),
            None => {
                let mut baseline = AssemblyBaseline {
                    live: world
                        .get_resource::<AcaciaRenderer>()
                        .map(|live| AcaciaRenderer::clone(&live)),
                    kinds: renderers
                        .as_deref()
                        .map(|renderers| renderers.kind_renderers().clone())
                        .unwrap_or_default(),
                };
                if let Some(renderers) = renderers.as_deref() {
                    renderers.apply_baseline_hooks(&mut baseline);
                }
                baseline
            }
        }
    };
    let level = quality_level(world, manifest, capabilities);
    let level_renderers = level.and_then(|level| manifest.quality_levels.get(level));
    let find = |id: AssetId| baked.iter().find(|renderer| renderer.id == id);
    let substitutions: HashMap<AssetId, AssetId> = level_renderers
        .map(|level| level.substitutions.iter().copied().collect())
        .unwrap_or_default();
    for (renderer, substitute) in &substitutions {
        if let (Some(renderer), Some(substitute)) = (find(*renderer), find(*substitute))
            && renderer.kind != substitute.kind
        {
            return Err(RenderConfigError::SubstituteOfAnotherKind {
                renderer: renderer.id,
                substitute: substitute.id,
            });
        }
    }
    let mut defaults = defaults_by_kind(&baked, &manifest.defaults)?;
    for default in defaults.values_mut() {
        if let Some(substitute) = substitutions.get(&default.id).copied().and_then(find) {
            *default = substitute;
        }
    }
    if let Some(level) = level_renderers {
        defaults.extend(defaults_by_kind(&baked, &level.defaults)?);
    }
    let live_kind = KINDS.into_iter().find(|kind| {
        !baseline.kinds.contains_key(kind)
            && (defaults.contains_key(kind) || baked.iter().any(|renderer| renderer.kind == *kind))
    });

    let mut live = baseline.live.clone();
    let mut kinds = baseline.kinds.clone();
    let mut renderers = HashMap::new();
    let mut diagnostics = Vec::new();
    {
        let registry = world.get_resource::<RenderFeatureConstructorRegistry>();
        for kind in KINDS {
            let base = match baseline.kinds.get(&kind) {
                Some(pipeline) => Some(pipeline),
                None if Some(kind) == live_kind => baseline.live.as_ref(),
                None => continue,
            };
            let default = defaults.get(&kind).copied();
            for renderer in baked
                .iter()
                .filter(|renderer| renderer.kind == kind && Some(renderer.id) != default.map(|default| default.id))
            {
                let mut pipeline = base.cloned().ok_or(RenderConfigError::MissingPipeline)?;
                diagnostics.extend(merge_with(registry.as_deref(), &renderer.config, &mut pipeline)?);
                renderers.insert(renderer.id, pipeline);
            }
            let Some(default) = default else {
                continue;
            };
            let pipeline = match kinds.get_mut(&kind) {
                Some(pipeline) => Some(pipeline),
                None => live.as_mut(),
            }
            .ok_or(RenderConfigError::MissingPipeline)?;
            diagnostics.extend(merge_with(registry.as_deref(), &default.config, pipeline)?);
        }
    }
    if let Some(capabilities) = capabilities {
        let mut pipelines: Vec<&mut AcaciaRenderer> = live.iter_mut().collect();
        let mut kinds_by_order: Vec<(CameraSourceKind, &mut AcaciaRenderer)> =
            kinds.iter_mut().map(|(kind, pipeline)| (*kind, pipeline)).collect();
        kinds_by_order.sort_unstable_by_key(|(kind, _)| *kind);
        pipelines.extend(kinds_by_order.into_iter().map(|(_, pipeline)| pipeline));
        let mut renderers_by_id: Vec<(AssetId, &mut AcaciaRenderer)> =
            renderers.iter_mut().map(|(id, pipeline)| (*id, pipeline)).collect();
        renderers_by_id.sort_unstable_by_key(|(id, _)| id.value());
        pipelines.extend(renderers_by_id.into_iter().map(|(_, pipeline)| pipeline));
        for pipeline in pipelines {
            let dropped = pipeline.drop_unsupported(capabilities);
            if dropped.is_empty() {
                continue;
            }
            for feature in dropped {
                let diagnostic = RenderFeatureDiagnostic::UnsupportedOnDevice { feature };
                if !diagnostics.contains(&diagnostic) {
                    diagnostics.push(diagnostic);
                }
            }
            pipeline
                .validate()
                .map_err(|errors| RenderConfigError::PipelineValidationFailed { errors })?;
        }
    }

    let previous = world
        .get_resource::<CameraRenderers>()
        .and_then(|renderers| renderers.assembled_quality_level());
    let target_settings = level_render_target(world, level, previous)?;

    if let Some(live) = live {
        world.insert_resource(live);
    }
    if let Some(target_settings) = target_settings {
        world.insert_resource(target_settings);
        crate::target_settings::fit_render_target_to_device(world);
    }
    let default_ids = defaults.iter().map(|(kind, default)| (*kind, default.id)).collect();
    let renderer_kinds: HashMap<AssetId, CameraSourceKind> =
        baked.iter().map(|renderer| (renderer.id, renderer.kind)).collect();
    if world.get_resource::<CameraRenderers>().is_none() {
        world.insert_resource(CameraRenderers::default());
    }
    let mut camera_renderers = world.resource_mut::<CameraRenderers>();
    camera_renderers.assembled(baseline, kinds, renderers, default_ids, renderer_kinds);
    camera_renderers.assembled_at(manifest.clone(), level, substitutions);
    camera_renderers.set_live_kind(live_kind);
    RenderFeatureConstructorRegistry::ensure_in(world).mark_assembled();
    world.remove_resource::<crate::camera_overrides::CameraOverrideFeatureCache>();
    for kind in KINDS {
        let Some(default) = defaults.get(&kind) else {
            continue;
        };
        apply_renderer_settings(world, kind, &default.config);
    }
    super::runtime::replay_after_assembly(world);
    tracing::info!("assembled the camera renderers from {} baked renderers", baked.len());
    Ok(diagnostics)
}

/// The baked renderer each of `defaults` names, by its kind. A kind named
/// twice is an error.
fn defaults_by_kind<'a>(
    baked: &'a [Baked],
    defaults: &[AssetId],
) -> Result<HashMap<CameraSourceKind, &'a Baked>, RenderConfigError> {
    let mut by_kind = HashMap::new();
    for default in defaults {
        let Some(renderer) = baked.iter().find(|renderer| renderer.id == *default) else {
            continue;
        };
        if by_kind.insert(renderer.kind, renderer).is_some() {
            return Err(RenderConfigError::DuplicateDefaultRenderer { kind: renderer.kind });
        }
    }
    Ok(by_kind)
}

/// The quality level to assemble `manifest` at: the one set on the
/// [`CameraRenderers`] while the manifest has it, else the last whose
/// minimum features a device with `capabilities` has, or none when no level
/// qualifies. An unknown device has every feature.
fn quality_level(
    world: &World,
    manifest: &RendererManifest,
    capabilities: Option<&GraphicsCapabilities>,
) -> Option<usize> {
    let count = manifest.quality_levels.len();
    let chosen = world
        .get_resource::<CameraRenderers>()
        .and_then(|renderers| renderers.quality_level());
    if let Some(level) = chosen.filter(|level| *level < count) {
        return Some(level);
    }
    let asset = world.get_resource::<AcaciaRenderPipelineAsset>();
    (0..count).rev().find(|&index| {
        let minimum = asset
            .as_deref()
            .and_then(|asset| asset.quality_levels.get(index))
            .map_or(GraphicsFeatures::empty(), AcaciaRenderQualityLevel::minimum_features);
        capabilities.is_none_or(|capabilities| capabilities.features.contains(minimum))
    })
}

/// The render target settings at quality `level`, when assembling at it
/// after `previous` may change them. Without the pipeline settings there is
/// nothing to change.
fn level_render_target(
    world: &World,
    level: Option<usize>,
    previous: Option<usize>,
) -> Result<Option<RenderTargetSettings>, RenderConfigError> {
    if level.is_none() && previous.is_none() {
        return Ok(None);
    }
    let Some(asset) = world.get_resource::<AcaciaRenderPipelineAsset>() else {
        return Ok(None);
    };
    let target = crate::graphics::with_graphics_options(world, asset.render_target_at(level));
    render_target_settings_from_config(&target).map(Some)
}

/// Assemble the renderers again from what they were last assembled from
/// when the quality level set changed, so a switch takes effect at the
/// start of the frame after it was set. A choice that selects the level the
/// renderers draw at assembles nothing. A switch that fails is logged and
/// dropped, and the renderers stay at their level.
pub(crate) fn switch_quality_level(world: &mut World) {
    let Some(manifest) = world
        .get_resource::<CameraRenderers>()
        .and_then(|renderers| renderers.pending_quality_switch().cloned())
    else {
        return;
    };
    let capabilities = device_capabilities(world);
    let level = quality_level(world, &manifest, capabilities.as_ref());
    let mut renderers = world.resource_mut::<CameraRenderers>();
    if level == renderers.assembled_quality_level() {
        renderers.settle_quality_switch();
        return;
    }
    match assemble_on(world, &manifest, capabilities.as_ref()) {
        Ok(diagnostics) => {
            for diagnostic in diagnostics {
                tracing::warn!("quality level switch: {diagnostic}");
            }
        }
        Err(error) => {
            tracing::error!("switching the quality level failed: {error}");
            world.resource_mut::<CameraRenderers>().cancel_quality_switch();
        }
    }
}

/// Apply a single binary-encoded [`AcaciaRendererConfig`] through
/// [`assemble_renderers`], replacing the renderers with a one-renderer manifest
/// for that config's camera kind.
pub fn apply_authored_config(
    world: &mut World,
    config_bytes: &[u8],
) -> Result<Vec<RenderFeatureDiagnostic>, RenderConfigError> {
    let config = AcaciaRendererConfig::from_binary(config_bytes)?;
    let kind = renderer_config_kind(&config);
    let id = match kind {
        CameraSourceKind::Camera3D => AssetId::from_stable_name("acacia.apply_config.camera3d"),
        CameraSourceKind::Camera2D => AssetId::from_stable_name("acacia.apply_config.camera2d"),
    };
    let manifest = RendererManifest {
        defaults: vec![id],
        renderers: vec![acacia_loader::BakedRenderer {
            id,
            pipeline: config_bytes.to_vec(),
        }],
        ..RendererManifest::default()
    };
    assemble_renderers(world, &manifest)
}

/// Apply the renderer settings of `config`, a renderer of camera kind
/// `kind`, with each of the kind's
/// [settings hooks](CameraRenderers::register_kind_settings), in the order
/// they were registered. Assembly applies each kind's default this way, and
/// so does a renderer applied in place of the live one.
pub fn apply_renderer_settings(world: &mut World, kind: CameraSourceKind, config: &AcaciaRendererConfig) {
    let Some(hooks) = world
        .get_resource::<CameraRenderers>()
        .map(|renderers| renderers.kind_settings(kind))
    else {
        return;
    };
    for apply in hooks {
        apply(world, config);
    }
}

#[cfg(test)]
#[path = "../tests/config/assembly/mod.rs"]
mod tests;
