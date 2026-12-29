//! Resolving a cloth's authored mesh into [`ClothGeometry`].
//!
//! This is the only part of the authoring path that touches the asset layer, so
//! it is the only part that needs acacia-mesh (and therefore acacia-gpu); the
//! derivation itself lives in [`crate::generate`]. A cloth whose mesh has not
//! arrived yet resolves to nothing and stays empty: the solver iterates an empty
//! particle list, which costs nothing and cannot panic, and the next frame after
//! the asset lands the cloth is populated.
//!
//! The per-mesh cache mirrors `MeshSampleDataCache` in acacia-vfx: the edge
//! deduplication and dihedral-angle pass runs once per unique mesh, and every
//! cloth referencing it copies the result.

use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Resource};
use acacia_loader::AssetServer;
use acacia_mesh::Mesh;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::cloth_data::Cloth;
use crate::generate::{ClothGeometry, clear_generated_geometry};

/// Resolve `mesh_id` through the server and build the cloth geometry for it.
///
/// `None` while the id is nil, unknown, or still loading, and for a mesh with no
/// usable triangles. Mirrors `acacia_vfx::shape::resolve_mesh_sample_data`:
/// prefer an existing handle, else start a load that resolves on a later frame.
pub fn resolve_cloth_geometry(server: &AssetServer, mesh_id: AssetId) -> Option<ClothGeometry> {
    if mesh_id == AssetId::NIL {
        return None;
    }
    let handle = server
        .get_handle::<Mesh>(mesh_id)
        .or_else(|| server.has_catalog_entry(mesh_id).then(|| server.load::<Mesh>(mesh_id)))?;
    if handle.state() != AssetState::Loaded {
        return None;
    }
    let mesh = handle.get()?;
    ClothGeometry::from_topology(
        acacia_mesh::engine::positions(&mesh),
        acacia_mesh::engine::indices(&mesh),
    )
}

/// Per-mesh cache of built [`ClothGeometry`], keyed by mesh [`AssetId`].
///
/// A mesh that has not resolved yet is not cached, so a cloth keeps asking until
/// the asset lands.
#[derive(Debug, Default)]
pub struct ClothGeometryCache {
    entries: HashMap<AssetId, ClothGeometry>,
}

impl Resource for ClothGeometryCache {}

impl ClothGeometryCache {
    /// Create an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Cached geometry for `mesh_id`, resolving and building it on a miss.
    pub fn get_or_build(&mut self, server: &AssetServer, mesh_id: AssetId) -> Option<&ClothGeometry> {
        if let Entry::Vacant(entry) = self.entries.entry(mesh_id) {
            entry.insert(resolve_cloth_geometry(server, mesh_id)?);
        }
        self.entries.get(&mesh_id)
    }

    /// Number of distinct meshes with cached geometry.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache holds no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether a mesh id already has cached geometry.
    pub fn contains(&self, mesh_id: AssetId) -> bool {
        self.entries.contains_key(&mesh_id)
    }
}

/// Generate particles and constraints for every cloth whose authored mesh has
/// changed since it was last generated.
///
/// Runs ahead of the fixed-update solver, and does nothing at all for a cloth
/// that is already up to date, so a populated cloth costs one id comparison per
/// frame.
pub fn cloth_geometry_system(
    mut cloths: Query<'_, &'static mut Cloth, Active>,
    server: Option<Res<'_, AssetServer>>,
    cache: Option<ResMut<'_, ClothGeometryCache>>,
) {
    let (Some(server), Some(mut cache)) = (server, cache) else {
        return;
    };

    cloths.each_mut(|mut cloth| {
        if cloth.mesh == cloth.generated_mesh {
            return;
        }
        if cloth.mesh == AssetId::NIL {
            clear_generated_geometry(&mut cloth);
            cloth.generated_mesh = AssetId::NIL;
            return;
        }
        let Some(geometry) = cache.get_or_build(&server, cloth.mesh) else {
            return;
        };
        geometry.apply_to(&mut cloth);
        cloth.generated_mesh = cloth.mesh;
    });
}

#[cfg(test)]
#[path = "tests/mesh_source/mod.rs"]
mod tests;
