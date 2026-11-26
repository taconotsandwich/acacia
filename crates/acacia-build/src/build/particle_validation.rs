//! Build-time particle validation.
//!
//! Every packed particle effect is checked twice. On its own, when the shader
//! step decodes it: an authoring error ([`acacia_vfx::validate_effect`]) fails
//! the build, naming the asset. Then against every packed emitter that plays
//! it, once the worlds are packed: a feature the emitter's backend does not
//! run (see [`acacia_vfx::CAPABILITIES`]) fails the build, naming the world
//! and the node. The runtime would skip that feature with a warning; the build
//! is where the author can still act on it. A node carries at most one
//! particle system per dimension: a CPU and a GPU one together fail the
//! build too.
//!
//! acacia-build links acacia-vfx only with a particle package. A build that
//! compiles neither holds no emitters, and fails on a particle effect asset.

#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
use std::collections::{HashMap, HashSet};
use std::path::Path;
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
use std::path::PathBuf;

use acacia_core::AssetId;
use acacia_node::{NodeComponentRegistry, NodeFile};
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
use acacia_vfx::{ParticleDimension, ParticleEffect, ValidationTarget};

use super::CliError;

/// The packed particle effects, by asset id.
#[derive(Debug, Default)]
pub(super) struct ParticleEffects {
    #[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
    effects: HashMap<AssetId, (String, ParticleEffect)>,
}

impl ParticleEffects {
    /// Decode one imported particle effect, check it on its own and keep it
    /// for the emitter check. `path` names the asset in diagnostics.
    #[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
    pub(super) fn decode(
        &mut self,
        id: AssetId,
        path: String,
        imported: &[u8],
    ) -> Result<(), CliError> {
        let decode_error = |error: &dyn std::fmt::Display| {
            CliError::Other(format!(
                "particle effect '{path}' ({id}) failed to decode imported binary output: {error}"
            ))
        };
        let value =
            acacia_binary::binary_value::decode(imported).map_err(|error| decode_error(&error))?;
        let effect = acacia_vfx::decode_effect(value).map_err(|error| decode_error(&error))?;
        self.insert(id, path, effect)
    }

    #[cfg(not(any(feature = "acacia-particles2d", feature = "acacia-particles3d")))]
    pub(super) fn decode(
        &mut self,
        id: AssetId,
        path: String,
        _imported: &[u8],
    ) -> Result<(), CliError> {
        Err(CliError::Other(format!(
            "particle effect '{path}' ({id}) needs the acacia-particles2d or acacia-particles3d engine package, which this build does not compile"
        )))
    }

    /// Check one decoded effect on its own and keep it for the emitter
    /// check. `path` names the asset in diagnostics.
    #[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
    fn insert(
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
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParticleEmitterUse {
    world: PathBuf,
    /// The node's position in its world, which tells apart nodes that share
    /// a name.
    node_index: usize,
    node: String,
    effect: AssetId,
    target: ValidationTarget,
}

/// No packed emitter exists without a particle package.
#[cfg(not(any(feature = "acacia-particles2d", feature = "acacia-particles3d")))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ParticleEmitterUse {}

/// The effect a particle system component's authored table plays, or `None`
/// when it does not decode as a `C`.
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn effect_of<C: serde::de::DeserializeOwned>(
    value: &acacia_binary::Value,
    effect: fn(&C) -> acacia_core::AssetRef<ParticleEffect>,
) -> Option<AssetId> {
    acacia_binary::from_value::<C>(value.clone())
        .ok()
        .map(|system| effect(&system).id())
}

/// The particle emitters of one expanded world, read before its components
/// are canonicalized (their authored values are plain tables then).
#[cfg(not(any(feature = "acacia-particles2d", feature = "acacia-particles3d")))]
pub(super) fn particle_emitters(
    _world: &Path,
    _file: &NodeFile,
    _registry: &NodeComponentRegistry,
) -> Vec<ParticleEmitterUse> {
    Vec::new()
}

/// The particle emitters of one expanded world, read before its components
/// are canonicalized (their authored values are plain tables then).
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
pub(super) fn particle_emitters(
    world: &Path,
    file: &NodeFile,
    registry: &NodeComponentRegistry,
) -> Vec<ParticleEmitterUse> {
    let mut uses = Vec::new();
    for (node_index, node) in file.nodes.iter().enumerate() {
        for (key, value) in node.components.iter() {
            let name = registry
                .get_by_name(key)
                .or_else(|| {
                    acacia_api_desc::DescriptorKey::new(key.clone())
                        .ok()
                        .and_then(|key| registry.get_by_descriptor_key(&key))
                })
                .map(|descriptor| descriptor.name);
            let decoded = match (name, value) {
                #[cfg(feature = "acacia-particles3d")]
                (Some("CpuParticleSystem3D"), value) => {
                    effect_of(value, |system: &acacia_particles3d::CpuParticleSystem3D| {
                        system.effect
                    })
                    .map(|id| (id, acacia_vfx::ParticleBackend::Cpu, ParticleDimension::D3))
                }
                #[cfg(feature = "acacia-particles3d")]
                (Some("GpuParticleSystem3D"), value) => {
                    effect_of(value, |system: &acacia_particles3d::GpuParticleSystem3D| {
                        system.effect
                    })
                    .map(|id| (id, acacia_vfx::ParticleBackend::Gpu, ParticleDimension::D3))
                }
                #[cfg(feature = "acacia-particles2d")]
                (Some("CpuParticleSystem2D"), value) => {
                    effect_of(value, |system: &acacia_particles2d::CpuParticleSystem2D| {
                        system.effect
                    })
                    .map(|id| (id, acacia_vfx::ParticleBackend::Cpu, ParticleDimension::D2))
                }
                #[cfg(feature = "acacia-particles2d")]
                (Some("GpuParticleSystem2D"), value) => {
                    effect_of(value, |system: &acacia_particles2d::GpuParticleSystem2D| {
                        system.effect
                    })
                    .map(|id| (id, acacia_vfx::ParticleBackend::Gpu, ParticleDimension::D2))
                }
                _ => None,
            };
            // A component that does not decode fails its own packing step.
            let Some((effect, backend, dimension)) = decoded else {
                continue;
            };
            uses.push(ParticleEmitterUse {
                world: world.to_path_buf(),
                node_index,
                node: node.name.to_string(),
                effect,
                target: ValidationTarget::new(backend, dimension),
            });
        }
    }
    uses
}

/// Fail the build when a node carries a CPU and a GPU particle system of one
/// dimension, or a packed emitter plays an effect using a feature its backend
/// does not run. Effects the project does not pack (an unresolved reference
/// fails earlier) are skipped.
#[cfg(not(any(feature = "acacia-particles2d", feature = "acacia-particles3d")))]
pub(super) fn validate_particle_emitters(
    _effects: &ParticleEffects,
    _emitters: &[ParticleEmitterUse],
) -> Result<(), CliError> {
    Ok(())
}

/// Fail the build when a node carries a CPU and a GPU particle system of one
/// dimension, or a packed emitter plays an effect using a feature its backend
/// does not run. Effects the project does not pack (an unresolved reference
/// fails earlier) are skipped.
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
pub(super) fn validate_particle_emitters(
    effects: &ParticleEffects,
    emitters: &[ParticleEmitterUse],
) -> Result<(), CliError> {
    let mut problems = Vec::new();
    let mut seen = HashSet::new();
    for emitter in emitters {
        let dimension = emitter.target.dimension;
        if !seen.insert((&emitter.world, emitter.node_index, dimension)) {
            let (cpu, gpu) = match dimension {
                ParticleDimension::D2 => ("CpuParticleSystem2D", "GpuParticleSystem2D"),
                _ => ("CpuParticleSystem3D", "GpuParticleSystem3D"),
            };
            problems.push(format!(
                "node '{}' in {} has both a {cpu} and a {gpu}; a node plays one particle system per dimension",
                emitter.node,
                emitter.world.display(),
            ));
        }
    }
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
        "particle systems are invalid:\n  - {}",
        problems.join("\n  - ")
    )))
}

#[cfg(all(
    test,
    any(feature = "acacia-particles2d", feature = "acacia-particles3d")
))]
#[path = "../tests/build/particle_validation_tests.rs"]
mod tests;
