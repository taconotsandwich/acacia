//! Blend shapes of a skinned mesh as scripts reach them: the weights a script
//! sets by name or by index, and what the morph target asset of the node
//! declares.

#[cfg(all(feature = "native-scripts", feature = "runtime-render"))]
mod script_world;

#[cfg(all(feature = "native-scripts", feature = "runtime-render"))]
pub use script_world::BlendShapes;

/// Why a blend-shape call on a node is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BlendShapeError {
    /// The node is dead.
    #[error("entity is not alive")]
    DeadNode,
    /// The node has no `SkinnedMeshRenderer`.
    #[error("entity has no SkinnedMeshRenderer")]
    MissingRenderer,
    /// The node has no morph target reference.
    #[error("entity has no blend shape target data")]
    MissingTargets,
    /// The node's morph target reference names no asset.
    #[error("blend shape target asset is not assigned")]
    UnassignedTargets,
    /// The morph target asset is not in the asset catalog.
    #[error("blend shape target asset is not in the asset catalog")]
    UncatalogedTargets,
    /// The morph target asset has not arrived yet: ask again on a later frame.
    #[error("blend shape target asset is still loading; retry on a later frame")]
    TargetsLoading,
    /// The morph target asset could not be loaded.
    #[error("blend shape target asset failed to load")]
    TargetsUnreadable,
    /// The morph target asset reads as loaded and holds nothing.
    #[error("blend shape target asset reports loaded but carries no data")]
    TargetsWithoutData,
    /// The loaded morph target asset declares no target of the name.
    #[error("mesh has no blend shape target of that name")]
    UnknownShape,
    /// The loaded morph target asset has no target at the index.
    #[error("blend shape index is out of range")]
    IndexOutOfRange,
    /// A weight outside 0 to 1, or one that is not a number.
    #[error("blend shape weight must be finite and in [0, 1]")]
    WeightOutOfRange,
}
