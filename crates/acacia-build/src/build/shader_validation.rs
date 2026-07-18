//! Pack-time shader validation.
//!
//! Two gates run during `acacia build`:
//!
//! * **Engine corpus** — [`step_validate_engine_shaders`] composes and
//!   naga-validates every variant of every engine shader registry via
//!   `acacia_shader_aot::validate_engine_corpus`. A failure here is a broken
//!   engine (a shader that cannot compile on any device), so the build fails
//!   with the aggregated report.
//! * **Packed project content** — [`PackedShaderAssets`] collects every
//!   packed `.wgsl` asset and particle-effect document while content groups
//!   are written, then validates them: shaders with `#import` resolution
//!   against the project's other packed `.wgsl` assets and span-carrying
//!   naga diagnostics, effects by composing and validating the exact
//!   `particle_sim` variant their modifier list derives.

use std::collections::BTreeMap;

use acacia_core::AssetId;

use crate::error::BuildError as CliError;

/// Registry type name the shader importer stamps on packed `.wgsl` assets.
const SHADER_TYPE_NAME: &str = "Shader";
/// Catalog type name of authored particle-effect `.acaciadata` documents.
const PARTICLE_EFFECT_TYPE_NAME: &str = "acacia.particles.ParticleEffect";

/// Validate the engine shader corpus once per build. Cheap (CPU-only
/// compose + naga validate) and gated hard: a corpus failure fails the
/// build with the aggregated per-variant report.
pub(super) fn step_validate_engine_shaders() -> Result<(), CliError> {
    eprintln!("validating engine shader corpus...");
    let report =
        acacia_shader_aot::validate_engine_corpus().map_err(|e| CliError::Other(e.to_string()))?;
    eprintln!("  engine shader corpus ok: {report}");
    Ok(())
}

/// One packed text asset relevant to shader validation.
struct PackedTextAsset {
    id: AssetId,
    /// Canonical project-relative path: the asset key minus its scheme.
    path: String,
    text: String,
}

/// Shader-relevant assets observed while packing content groups. Feed every
/// packed asset through [`observe`](Self::observe), then run
/// [`validate`](Self::validate) once all groups are collected — imports may
/// cross group boundaries, so validation needs the whole packed shader set.
#[derive(Default)]
pub(super) struct PackedShaderAssets {
    shaders: Vec<PackedTextAsset>,
    effects: Vec<PackedTextAsset>,
}

impl PackedShaderAssets {
    pub(super) fn observe(
        &mut self,
        id: AssetId,
        key: &str,
        type_name: &str,
        data: &[u8],
    ) -> Result<(), CliError> {
        let bucket = match type_name {
            SHADER_TYPE_NAME => &mut self.shaders,
            PARTICLE_EFFECT_TYPE_NAME => &mut self.effects,
            _ => return Ok(()),
        };
        let text = std::str::from_utf8(data).map_err(|e| {
            CliError::Other(format!(
                "packed asset '{key}' ({id}) is not valid UTF-8: {e}"
            ))
        })?;
        bucket.push(PackedTextAsset {
            id,
            path: virtual_path(key),
            text: text.to_string(),
        });
        Ok(())
    }

    pub(super) fn validate(&self) -> Result<(), CliError> {
        if self.shaders.is_empty() && self.effects.is_empty() {
            return Ok(());
        }

        let imports: BTreeMap<String, String> = self
            .shaders
            .iter()
            .map(|s| (s.path.clone(), s.text.clone()))
            .collect();

        for shader in &self.shaders {
            acacia_shader_aot::validate_wgsl_source(&shader.path, &shader.text, &imports).map_err(
                |e| {
                    CliError::Other(format!(
                        "packed shader asset '{}' ({}) failed validation:\n{e}",
                        shader.path, shader.id
                    ))
                },
            )?;
        }

        for effect in &self.effects {
            acacia_shader_aot::validate_particle_effect_toml(&effect.text).map_err(|e| {
                CliError::Other(format!(
                    "particle effect '{}' ({}) failed shader validation: {e}",
                    effect.path, effect.id
                ))
            })?;
        }

        eprintln!(
            "  validated {} shader asset(s), {} particle effect(s)",
            self.shaders.len(),
            self.effects.len()
        );
        Ok(())
    }
}

/// Canonical project-relative path for diagnostics and `#import` resolution:
/// the asset key with its `scheme://` prefix stripped (e.g.
/// `project://assets/shaders/a.wgsl` -> `assets/shaders/a.wgsl`).
fn virtual_path(key: &str) -> String {
    match key.split_once("://") {
        Some((_, rest)) => rest.to_string(),
        None => key.to_string(),
    }
}
