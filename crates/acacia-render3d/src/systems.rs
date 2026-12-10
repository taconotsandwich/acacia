use acacia_core::AssetState;
use acacia_core::Entity;
use acacia_ecs::Active;
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::RenderLayers;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_loader::AssetServer;

use crate::camera_selection3d::{ExclusiveCamera3D, select_main_camera3d};
use crate::camera3d::Camera3D;
use crate::components::{BillboardRenderer, MeshFilter3D};
use crate::instance_buffer::billboard_bounding_radius;
use crate::visibility::{VisibilityBitset3D, render_bounding_sphere};

/// Resolves authored mesh asset IDs to the live `AssetServer` handles.
///
/// Node files store stable mesh IDs. When a node is loaded, `MeshFilter3D` starts
/// with an unloaded handle containing that ID; this pass replaces it with the
/// server-owned handle so culling and GPU upload can observe the loaded mesh.
pub fn sync_referenced_mesh_assets(
    server: Option<acacia_ecs::Res<'_, AssetServer>>,
    mut mesh_filters: Query<'_, &mut MeshFilter3D, Active>,
) {
    let Some(server) = server else {
        return;
    };

    for filter in mesh_filters.iter_mut() {
        sync_mesh_handle(&server, &mut filter.mesh);
        for lod_mesh in &mut filter.lod_meshes {
            sync_mesh_handle(&server, lod_mesh);
        }
    }
}

fn sync_mesh_handle(server: &AssetServer, handle: &mut acacia_loader::Handle<acacia_mesh::Mesh>) {
    let id = handle.id();
    if id == acacia_core::AssetId::NIL || handle.state() == AssetState::Loaded {
        return;
    }

    if let Some(server_handle) = server.get_handle::<acacia_mesh::Mesh>(id) {
        *handle = server_handle;
        return;
    }

    if server.has_catalog_entry(id) {
        *handle = server.load::<acacia_mesh::Mesh>(id);
    }
}

type CullRenderableQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static GlobalTransform3D,
        &'static MeshFilter3D,
        Option<&'static RenderLayers>,
        Option<&'static crate::SkinnedMeshRenderer3D>,
    ),
    Active,
>;

type CullBillboardQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static GlobalTransform3D,
        &'static BillboardRenderer,
        Option<&'static RenderLayers>,
    ),
    Active,
>;

/// Frustum culling system. Runs in PreRender after transform propagation.
///
/// Finds the highest-priority enabled camera an [`ExclusiveCamera3D`] admits,
/// extracts its frustum, then tests
/// each renderable entity's bounding sphere against the frustum. Results are
/// written to the `VisibilityBitset3D` resource -- one bit per entity index.
pub fn frustum_cull_system(
    cameras: Query<'_, (Entity, &Camera3D, &GlobalTransform3D), Active>,
    exclusive: Option<Res<'_, ExclusiveCamera3D>>,
    renderables: CullRenderableQuery<'_>,
    billboards: CullBillboardQuery<'_>,
    mut visibility: ResMut<VisibilityBitset3D>,
) {
    visibility.clear();
    let admitted: Vec<_> = cameras
        .iter()
        .filter(|(entity, _, _)| ExclusiveCamera3D::admits(exclusive.as_deref(), *entity))
        .collect();
    let Some((_, camera, cam_transform)) = select_main_camera3d(
        admitted
            .iter()
            .map(|(entity, camera, transform)| (*entity, (*camera).clone(), **transform)),
    )
    .or_else(|| {
        admitted
            .into_iter()
            .max_by_key(|(_, c, _)| c.priority)
            .map(|(entity, camera, transform)| (entity, camera.clone(), *transform))
    }) else {
        return;
    };

    let frustum = camera.frustum(&cam_transform);

    for (entity, transform, mesh_filter, layers, skinned) in renderables.iter() {
        let entity_layers = layers.copied().unwrap_or_default();
        if !entity_layers.intersects(camera.culling_mask) {
            continue;
        }
        let Some(mesh) = mesh_filter.mesh.get() else {
            continue;
        };
        let (center, radius) = render_bounding_sphere(&mesh.bounds, transform, skinned);
        visibility.set(entity.index(), frustum.contains_sphere(center, radius));
    }

    for (entity, transform, billboard, layers) in billboards.iter() {
        let entity_layers = layers.copied().unwrap_or_default();
        if !entity_layers.intersects(camera.culling_mask) {
            continue;
        }
        let radius = billboard_bounding_radius(billboard.size, transform.scale);
        if frustum.contains_sphere(transform.position, radius) {
            visibility.set(entity.index(), true);
        }
    }
}

#[cfg(test)]
#[path = "tests/systems/mod.rs"]
mod tests;
