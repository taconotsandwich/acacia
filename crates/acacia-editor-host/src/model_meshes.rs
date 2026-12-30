//! The meshes of a loaded model, as the package that draws meshes reads
//! them: the mesh and material each node draws, its world transform and
//! whether it casts shadows. Tools that turn a model into other assets read
//! them through here rather than knowing 3D rendering.

use acacia_core::{AssetId, Entity, ShadowCastingMode};
use acacia_ecs::{World, WorldTransform3D};

/// The mesh one node of a loaded model draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelMesh {
    pub mesh: AssetId,
    pub material: AssetId,
    pub transform: WorldTransform3D,
    pub shadow_casting_mode: ShadowCastingMode,
}

/// How the package that draws meshes reads the mesh an entity draws: `None`
/// when the entity draws none, or what a mesh entity lacks, such as "has no
/// material renderer".
pub type ReadModelMesh = fn(&World, Entity) -> Result<Option<ModelMesh>, &'static str>;

/// The model mesh reader of the package that draws meshes.
pub struct ModelMeshReader {
    pub package: &'static str,
    pub read: ReadModelMesh,
}
