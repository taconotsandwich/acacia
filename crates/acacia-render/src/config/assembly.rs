//! Assembling the renderers every camera draws with, from what the plugins
//! registered and the renderers a project baked.

use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::RendererManifest;
use acacia_rhi::GraphicsCapabilities;

use crate::pipeline::AssemblyBaseline;
use crate::{AcaciaRenderer, CameraRenderers, CameraSourceKind};

use super::registry::merge_with;
use super::{
    AcaciaRendererConfig, RenderConfigError, RenderFeatureConstructorRegistry, RenderFeatureDiagnostic,
    is_2d_renderer_config,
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
/// For each kind, every baked renderer of it but its default composes onto
/// a copy of the kind's renderer as the plugins built it, for the cameras
/// that name it, and its default merges into that renderer in place. Each
/// kind's [settings hooks](CameraRenderers::register_kind_settings) then
/// apply its default. A renderer drops each feature the graphics device
/// cannot draw, and its slots are validated again.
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
    let capabilities = world
        .get_resource::<acacia_gpu::GpuDevice>()
        .map(|gpu| gpu.capabilities().clone());
    assemble_on(world, manifest, capabilities.as_ref())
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
            let kind = if is_2d_renderer_config(&config) {
                CameraSourceKind::Camera2D
            } else {
                CameraSourceKind::Camera3D
            };
            Ok(Baked {
                id: renderer.id,
                kind,
                config,
            })
        })
        .collect::<Result<Vec<_>, RenderConfigError>>()?;
    let baseline = {
        let renderers = world.get_resource::<CameraRenderers>();
        match renderers.as_deref().and_then(CameraRenderers::baseline) {
            Some(baseline) => baseline.clone(),
            None => AssemblyBaseline {
                live: world
                    .get_resource::<AcaciaRenderer>()
                    .map(|live| AcaciaRenderer::clone(&live)),
                kinds: renderers
                    .as_deref()
                    .map(|renderers| renderers.kind_renderers().clone())
                    .unwrap_or_default(),
            },
        }
    };
    let defaults: HashMap<CameraSourceKind, &Baked> = KINDS
        .into_iter()
        .filter_map(|kind| {
            let default = match kind {
                CameraSourceKind::Camera2D => manifest.default_camera2d,
                _ => manifest.default_camera3d,
            }?;
            baked
                .iter()
                .find(|renderer| renderer.id == default)
                .map(|renderer| (kind, renderer))
        })
        .collect();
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

    if let Some(live) = live {
        world.insert_resource(live);
    }
    let default_ids = defaults.iter().map(|(kind, default)| (*kind, default.id)).collect();
    if world.get_resource::<CameraRenderers>().is_none() {
        world.insert_resource(CameraRenderers::default());
    }
    world
        .resource_mut::<CameraRenderers>()
        .assembled(baseline, kinds, renderers, default_ids);
    RenderFeatureConstructorRegistry::ensure_in(world).mark_assembled();
    for kind in KINDS {
        let Some(default) = defaults.get(&kind) else {
            continue;
        };
        let hooks = world.resource::<CameraRenderers>().kind_settings(kind);
        for apply in hooks {
            apply(world, &default.config);
        }
    }
    tracing::info!("assembled the camera renderers from {} baked renderers", baked.len());
    Ok(diagnostics)
}

#[cfg(test)]
#[path = "../tests/config/assembly/mod.rs"]
mod tests;
