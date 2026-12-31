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

use acacia_node::{NodeDimension, NodeFile, engine::node_dimension_from_serialized_key};

use super::BuildError;
use super::particle_validation::ParticleEmitterUse;

/// The dimensions of the nodes a build packs. A runtime decodes the transform
/// of a 2D or 3D node only with that dimension's engine slice.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct NodeDimensions {
    d2: bool,
    d3: bool,
}

impl NodeDimensions {
    /// Add the dimensions of one packed node file.
    pub(super) fn observe(&mut self, file: &NodeFile) {
        for node in &file.nodes {
            match node.dimension.as_deref().and_then(node_dimension_from_serialized_key) {
                Some(NodeDimension::D2) => self.d2 = true,
                Some(NodeDimension::D3) => self.d3 = true,
                Some(NodeDimension::General) | None => {}
            }
        }
    }

    pub(super) fn merge(&mut self, other: Self) {
        self.d2 |= other.d2;
        self.d3 |= other.d3;
    }

    /// The runtime features that decode these dimensions.
    pub(super) fn cargo_features(self) -> impl Iterator<Item = &'static str> {
        [(self.d2, "dimension-2d"), (self.d3, "dimension-3d")]
            .into_iter()
            .filter_map(|(packed, feature)| packed.then_some(feature))
    }
}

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
    dimensions: NodeDimensions,
}

impl PackedNodeCapabilities {
    /// Fold one packed world into the set.
    pub(super) fn observe(&mut self, source_path: &Path, file: &NodeFile) {
        if self.references.is_none() && file.nodes.iter().any(|node| !node.refs.is_empty()) {
            self.references = Some(source_path.to_path_buf());
        }
        self.dimensions.observe(file);
    }

    /// Add the dimensions of the node assets in the content groups, which
    /// scripts instantiate at run time.
    pub(super) fn add_dimensions(&mut self, dimensions: NodeDimensions) {
        self.dimensions.merge(dimensions);
    }

    /// The dimensions of every packed node.
    pub(super) fn dimensions(&self) -> NodeDimensions {
        self.dimensions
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
/// The packed worlds determine the default in every profile. A declaration
/// can force the decoder in. Disabling it when a world requires it is an
/// error that names the world.
pub(super) fn node_reference_cargo_feature(
    declared: Option<bool>,
    packed: &PackedNodeCapabilities,
) -> Result<Option<String>, BuildError> {
    if let (Some(false), Some(world)) = (declared, packed.references()) {
        return Err(crate::error::AssetBuildError::NodeReferencesDisabledButPresent {
            world: world.to_path_buf(),
        }
        .into());
    }
    let enabled = declared.unwrap_or_else(|| packed.references().is_some());
    Ok(enabled.then(|| "node-references".to_string()))
}
