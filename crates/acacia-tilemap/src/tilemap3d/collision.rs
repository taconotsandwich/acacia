//! Tilemap3D collision: one `Collider3D` child entity per chunk, holding a
//! `ColliderShape3D::Mesh`.
//!
//! Generation is opt-in like Tilemap2D's: it runs only for tilemaps whose
//! entity carries a `Rigidbody3D`, and each chunk child resolves onto that
//! body through the physics child-collider query. A child holds an identity
//! `Transform3D`, the trimesh in tilemap-local space (the tilemap's
//! scale baked in, since physics ignores body scale) and the settings of the
//! tilemap's own `Collider3D`: trigger flag, surface, filter, offset, density
//! and contact skin.
//!
//! [`ChunkColliderState`] on the tilemap records the revision each chunk was
//! built at, so an edit replaces only the dirty chunk's child. A new tileset,
//! scale, cell size, tile anchor or collider setting rebuilds every chunk. A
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
    ChunkColliderChild, ChunkColliderState, GENERATE_TILEMAP3D_COLLIDERS_SET, generate_tilemap_3d_colliders_system,
};
