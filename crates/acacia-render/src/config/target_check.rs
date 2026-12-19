//! What the baked renderers lose on the weakest graphics device a build
//! target runs, for the build to report before any device draws them. That
//! device is the WebGPU floor, which every backend a player draws with meets.

use acacia_loader::RendererManifest;
use acacia_rhi::GraphicsCapabilities;

use crate::{CameraSourceKind, RenderingPath};

use super::{
    AcaciaRendererConfig, ProjectRendererCompileError, RenderConfigError, RenderFeatureConstructorRegistry,
    RenderFeatureDiagnostic, authored_rendering_path, renderer_config_kind,
};

/// What the renderers of `manifest` drop on a device with only
/// [`GraphicsCapabilities::webgpu`]: [`RenderFeatureDiagnostic::UnsupportedOnDevice`]
/// once for each feature `registry` constructs whose
/// [`supported_on`](crate::AcaciaRenderFeature::supported_on) is false there,
/// as assembling them on such a device would. A feature no constructor in
/// `registry` builds is left unchecked. A 3D renderer draws on the rendering
/// path it names, else the default one; dropping a feature that path
/// [cannot draw without](crate::AcaciaRenderFeature::required_by) is
/// [`RenderConfigError::RequiredFeatureUnsupported`], and every error names
/// its renderer.
pub fn check_renderers_on_webgpu(
    manifest: &RendererManifest,
    registry: &RenderFeatureConstructorRegistry,
) -> Result<Vec<RenderFeatureDiagnostic>, ProjectRendererCompileError> {
    check_renderers_on(manifest, registry, &GraphicsCapabilities::webgpu())
}

/// [`check_renderers_on_webgpu`] on a device with only `capabilities`.
fn check_renderers_on(
    manifest: &RendererManifest,
    registry: &RenderFeatureConstructorRegistry,
    capabilities: &GraphicsCapabilities,
) -> Result<Vec<RenderFeatureDiagnostic>, ProjectRendererCompileError> {
    let mut diagnostics = Vec::new();
    for renderer in &manifest.renderers {
        check_renderer_on(&renderer.pipeline, registry, capabilities, &mut diagnostics).map_err(|source| {
            ProjectRendererCompileError::CompileRenderer {
                id: renderer.id,
                source,
            }
        })?;
    }
    Ok(diagnostics)
}

fn check_renderer_on(
    pipeline: &[u8],
    registry: &RenderFeatureConstructorRegistry,
    capabilities: &GraphicsCapabilities,
    diagnostics: &mut Vec<RenderFeatureDiagnostic>,
) -> Result<(), RenderConfigError> {
    let config = AcaciaRendererConfig::from_binary(pipeline)?;
    let kind = renderer_config_kind(&config);
    let path = match kind {
        CameraSourceKind::Camera3D => Some(authored_rendering_path(&config)?.unwrap_or_default()),
        CameraSourceKind::Camera2D => None,
    };
    for authored in &config.features {
        if !registry.contains(&authored.id) {
            continue;
        }
        let feature = registry.construct(&authored.id, &authored.settings, kind)?;
        if feature.supported_on(capabilities) {
            continue;
        }
        if let Some(path) = path.filter(|path: &RenderingPath| feature.required_by().contains(*path)) {
            return Err(RenderConfigError::RequiredFeatureUnsupported {
                feature: feature.id(),
                path,
            });
        }
        let diagnostic = RenderFeatureDiagnostic::UnsupportedOnDevice { feature: feature.id() };
        if !diagnostics.contains(&diagnostic) {
            diagnostics.push(diagnostic);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/config/target_check/mod.rs"]
mod tests;
