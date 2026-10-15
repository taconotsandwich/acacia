//! Build-time particle validation.
//!
//! Every packed particle effect is checked twice. On its own, when the shader
//! step decodes it: an authoring error ([`acacia_vfx::validate_effect`]) fails
//! the build, naming the asset. Then against every packed emitter that plays
//! it, once the worlds are packed: a feature the emitter's backend does not
//! run (see [`acacia_vfx::CAPABILITIES`]) fails the build, naming the world
//! and the node. The runtime would skip that feature with a warning; the build
//! is where the author can still act on it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_node::{NodeComponentRegistry, NodeFile};
use acacia_vfx::{ParticleDimension, ParticleEffect, ValidationTarget};

use super::CliError;

/// Node component names of the two particle emitters.
const EMITTER_3D: &str = "ParticleSystem3D";
const EMITTER_2D: &str = "ParticleSystem2D";

/// The packed particle effects, by asset id.
#[derive(Debug, Default)]
pub(super) struct ParticleEffects {
    effects: HashMap<AssetId, (String, ParticleEffect)>,
}

impl ParticleEffects {
    /// Check one decoded effect on its own and keep it for the emitter
    /// check. `path` names the asset in diagnostics.
    pub(super) fn insert(
        &mut self,
        id: AssetId,
        path: String,
        effect: ParticleEffect,
    ) -> Result<(), CliError> {
        let errors: Vec<String> = acacia_vfx::validate_effect(&effect)
            .errors()
            .map(ToString::to_string)
            .collect();
        if !errors.is_empty() {
            return Err(CliError::Other(format!(
                "particle effect '{path}' ({id}) is invalid:\n  - {}",
                errors.join("\n  - ")
            )));
        }
        self.effects.insert(id, (path, effect));
        Ok(())
    }
}

/// One packed emitter: where it is, what it plays, and on what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParticleEmitterUse {
    world: PathBuf,
    node: String,
    effect: AssetId,
    target: ValidationTarget,
}

/// The particle emitters of one expanded world, read before its components
/// are canonicalized (their authored values are plain tables then).
pub(super) fn particle_emitters(
    world: &Path,
    file: &NodeFile,
    registry: &NodeComponentRegistry,
) -> Vec<ParticleEmitterUse> {
    let mut uses = Vec::new();
    for node in &file.nodes {
        for (key, value) in node.components.iter() {
            let name = registry
                .get_by_name(key)
                .or_else(|| {
                    acacia_api_desc::DescriptorKey::new(key.clone())
                        .ok()
                        .and_then(|key| registry.get_by_descriptor_key(&key))
                })
                .map(|descriptor| descriptor.name);
            let decoded = match name {
                Some(EMITTER_3D) => {
                    acacia_binary::from_value::<acacia_vfx::ParticleSystem3D>(value.clone())
                        .ok()
                        .map(|emitter| {
                            (emitter.effect.id(), emitter.backend, ParticleDimension::D3)
                        })
                }
                Some(EMITTER_2D) => {
                    acacia_binary::from_value::<acacia_vfx::ParticleSystem2D>(value.clone())
                        .ok()
                        .map(|emitter| {
                            (emitter.effect.id(), emitter.backend, ParticleDimension::D2)
                        })
                }
                _ => None,
            };
            // A component that does not decode fails its own packing step.
            let Some((effect, backend, dimension)) = decoded else {
                continue;
            };
            uses.push(ParticleEmitterUse {
                world: world.to_path_buf(),
                node: node.name.to_string(),
                effect,
                target: ValidationTarget::new(backend, dimension),
            });
        }
    }
    uses
}

/// Fail the build when a packed emitter plays an effect using a feature its
/// backend does not run. Effects the project does not pack (an unresolved
/// reference fails earlier) are skipped.
pub(super) fn validate_particle_emitters(
    effects: &ParticleEffects,
    emitters: &[ParticleEmitterUse],
) -> Result<(), CliError> {
    let mut problems = Vec::new();
    for emitter in emitters {
        let Some((path, effect)) = effects.effects.get(&emitter.effect) else {
            continue;
        };
        let report = acacia_vfx::validate_effect_for(effect, emitter.target);
        for diagnostic in report.errors() {
            problems.push(format!(
                "node '{}' in {} plays '{path}' on the {:?} {:?} backend: {diagnostic}",
                emitter.node,
                emitter.world.display(),
                emitter.target.dimension,
                emitter.target.backend,
            ));
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(CliError::Other(format!(
        "particle emitters use effect features their backend does not run:\n  - {}",
        problems.join("\n  - ")
    )))
}

#[cfg(test)]
#[path = "../tests/build/particle_validation_tests.rs"]
mod tests;
