//! The mesh lookups and the box math that drawing and collision share.

use acacia_core::AssetId;
use acacia_loader::{AssetServer, Handle};
use acacia_mesh::Mesh;
use glam::{Affine3A, Vec3};

/// The handle of mesh `id`, starting its load when nothing asked for it yet.
pub(super) fn mesh_handle(server: Option<&AssetServer>, id: AssetId) -> Handle<Mesh> {
    match server {
        Some(server) => server
            .get_handle::<Mesh>(id)
            .unwrap_or_else(|| server.load::<Mesh>(id)),
        None => Handle::new(id),
    }
}

/// The axis-aligned box around the box `min..max` under `transform`.
pub(super) fn transformed_box(min: Vec3, max: Vec3, transform: Affine3A) -> (Vec3, Vec3) {
    let center = transform.transform_point3((min + max) * 0.5);
    let half = (max - min) * 0.5;
    let matrix = transform.matrix3;
    let extent = Vec3::new(
        matrix.row(0).abs().dot(half.into()),
        matrix.row(1).abs().dot(half.into()),
        matrix.row(2).abs().dot(half.into()),
    );
    (center - extent, center + extent)
}
