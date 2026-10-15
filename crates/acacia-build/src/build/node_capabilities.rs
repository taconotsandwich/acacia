//! Runtime node capabilities derived from the content a build actually packs.
//!
//! The engine's other capability knobs are declared: the author lists what the
//! game needs and the build validates content against the list. Node decoding
//! does not need the declaration — the packed files already say what they use,
//! and the build holds every one of them in memory a step before it compiles
//! the runtime. Deriving from there means a project that never authored a
//! feature never pays for its decoder, without anyone having to know the knob
//! exists.

use std::path::{Path, PathBuf};

use acacia_node::NodeFile;

use crate::platform::BuildProfile;

use super::particle_validation::ParticleEmitterUse;
use super::CliError;

/// What the packed worlds need from the runtime's node decoder.
///
/// Read from the expanded trees at the moment they are written, which is the
/// only place the shipped bytes exist: an authored world is not the world that
/// ships (instancing expands during packing), and the import store additionally
/// holds prefabs no player ever loads.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct PackedNodeCapabilities {
    /// The first packed world carrying serialized reference tables, if any.
    /// Keeping the path rather than a flag lets a conflicting declaration name
    /// the file whose author has to act.
    references: Option<PathBuf>,
    /// The particle emitters the packed worlds hold, for the particle
    /// validation ([`super::particle_validation`]).
    particle_emitters: Vec<ParticleEmitterUse>,
}

impl PackedNodeCapabilities {
    /// Fold one packed world into the set.
    pub(super) fn observe(&mut self, source_path: &Path, file: &NodeFile) {
        if self.references.is_none() && file.nodes.iter().any(|node| !node.refs.is_empty()) {
            self.references = Some(source_path.to_path_buf());
        }
    }

    /// Record the particle emitters of one packed world.
    pub(super) fn observe_particle_emitters(&mut self, emitters: Vec<ParticleEmitterUse>) {
        self.particle_emitters.extend(emitters);
    }

    /// The packed particle emitters.
    pub(super) fn particle_emitters(&self) -> &[ParticleEmitterUse] {
        &self.particle_emitters
    }

    /// The world that made the reference decoder necessary, if one did.
    pub(super) fn references(&self) -> Option<&Path> {
        self.references.as_deref()
    }
}

/// The `node-references` cargo feature for this build, reconciling the
/// project's declaration against what the packed worlds carry.
///
/// Derivation is the default. A declaration overrides it in one direction only:
/// it can force the decoder in, but turning it off under content that needs it
/// is a hard error naming the world, never a silent override that would surface
/// as a load failure on a player's machine. That error stands in both profiles
/// — the declaration is equally wrong either way, and the dev loop is where it
/// costs least to find.
///
/// Dev builds otherwise keep the full surface, matching every other knob here,
/// so a world gaining its first reference never forces a runtime rebuild.
pub(super) fn node_reference_cargo_feature(
    declared: Option<bool>,
    packed: &PackedNodeCapabilities,
    profile: BuildProfile,
) -> Result<Option<String>, CliError> {
    if let (Some(false), Some(world)) = (declared, packed.references()) {
        return Err(CliError::Other(format!(
            "[build.features] node_references = false, but '{}' packs serialized \
             reference tables; remove the setting to let the build derive it, or \
             clear the references from the world",
            world.display()
        )));
    }
    let enabled = profile != BuildProfile::Release
        || declared.unwrap_or_else(|| packed.references().is_some());
    Ok(enabled.then(|| "node-references".to_string()))
}
