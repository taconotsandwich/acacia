//! Tilemap3D collision: one `Collider3D::TriMesh` child entity per chunk.
//!
//! Generation is opt-in like Tilemap2D's: it runs only for tilemaps whose
//! entity carries a `Rigidbody3D`, and each chunk child resolves onto that
//! body through the physics child-collider query. A child holds an identity
//! `LocalTransform3D`, the trimesh in tilemap-local space (the tilemap's
//! scale baked in, since physics ignores body scale) and a copy of the
//! tilemap's `ColliderProps3D`.
//!
//! [`ChunkColliderState`] on the tilemap records the revision each chunk was
//! built at, so an edit replaces only the dirty chunk's child. A new tileset,
//! scale, cell size, tile anchor or `ColliderProps3D` rebuilds every chunk. A
//! tileset or mesh that is still loading keeps the colliders already there
//! and retries next frame.
//!
//! The triangle build in `merge` also gives navigation the collision
//! triangles of its tiles, so it compiles for `navigation-3d` alone.

pub(super) mod merge;
#[cfg(feature = "physics-3d")]
mod system;

#[cfg(feature = "physics-3d")]
pub use system::{
    generate_tilemap3d_colliders_system, ChunkColliderChild, ChunkColliderState,
    GENERATE_TILEMAP3D_COLLIDERS_SET,
};
