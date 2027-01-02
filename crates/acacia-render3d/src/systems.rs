use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetState, Entity, Frustum};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, RenderLayers, World, WorldTransform3D};
use acacia_loader::{AssetServer, Handle};
use acacia_mesh::Mesh;
use acacia_render::CullingParams;

use crate::camera_selection3d::{ExclusiveCamera3D, select_main_camera_3d};
use crate::camera3d::Camera3D;
use crate::components::{BillboardRenderer, MeshFilter, MeshRenderer};
use crate::instance_buffer::billboard_bounding_radius;
use crate::instanced_mesh::InstancedMeshRenderer;
use crate::runtime_mesh::RuntimeMeshRegistry;
use crate::visibility::{VisibilityBitset3D, render_bounding_sphere};

/// Resolves authored mesh asset IDs to the live `AssetServer` handles.
///
/// Node files store stable mesh IDs. When a node is loaded, `MeshFilter` starts
/// with an unloaded handle containing that ID; this pass replaces it with the
/// server-owned handle so culling and GPU upload can observe the loaded mesh.
/// A filter it assigns no handle is only read, so it does not count as
/// changed.
pub fn sync_referenced_mesh_assets(
    server: Option<acacia_ecs::Res<'_, AssetServer>>,
    mut mesh_filters: Query<'_, &mut MeshFilter, Active>,
    mut instanced_meshes: Query<'_, &mut InstancedMeshRenderer, Active>,
) {
    let Some(server) = server else {
        return;
    };

    for mut filter in mesh_filters.iter_mut() {
        if filter.runtime_mesh.is_some() {
            continue;
        }
        if let Some(handle) = server_mesh_handle(&server, &filter.mesh) {
            filter.mesh = handle;
        }
        // By index: walking the levels mutably would mark the filter changed.
        for level in 0..filter.lod_meshes.len() {
            if let Some(handle) = server_mesh_handle(&server, &filter.lod_meshes[level]) {
                filter.lod_meshes[level] = handle;
            }
        }
    }

    for mut renderer in instanced_meshes.iter_mut() {
        if renderer.runtime_mesh.is_some() {
            continue;
        }
        if let Some(handle) = server_mesh_handle(&server, &renderer.mesh) {
            renderer.mesh = handle;
        }
    }
}

/// The server's handle for the mesh `handle` names, when `handle` has not
/// loaded: the one the server holds, else one it starts loading from its
/// catalog. `None` leaves `handle` as it is.
fn server_mesh_handle(server: &AssetServer, handle: &Handle<Mesh>) -> Option<Handle<Mesh>> {
    let id = handle.id();
    if id == acacia_core::AssetId::NIL || handle.state() == AssetState::Loaded {
        return None;
    }
    server
        .get_handle::<Mesh>(id)
        .or_else(|| server.has_catalog_entry(id).then(|| server.load::<Mesh>(id)))
}

type CullRenderableQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static WorldTransform3D,
        &'static MeshFilter,
        Option<&'static MeshRenderer>,
        Option<&'static RenderLayers>,
        Option<&'static crate::SkinnedMeshRenderer>,
    ),
    Active,
>;

type CullBillboardQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static WorldTransform3D,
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
    cameras: Query<'_, (Entity, &Camera3D, &WorldTransform3D), Active>,
    exclusive: Option<Res<'_, ExclusiveCamera3D>>,
    runtime_meshes: Option<Res<'_, RuntimeMeshRegistry>>,
    renderables: CullRenderableQuery<'_>,
    billboards: CullBillboardQuery<'_>,
    mut visibility: ResMut<VisibilityBitset3D>,
) {
    visibility.clear();
    let admitted: Vec<_> = cameras
        .iter()
        .filter(|(entity, _, _)| ExclusiveCamera3D::admits(exclusive.as_deref(), *entity))
        .collect();
    let Some((_, camera, cam_transform)) = select_main_camera_3d(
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
    let runtime_meshes = runtime_meshes.as_deref();

    for (entity, transform, mesh_filter, mesh_renderer, layers, skinned) in renderables.iter() {
        if mesh_renderer.is_some_and(|renderer| {
            !acacia_core::engine::shadow_casting_mode_draws_in_scene(renderer.shadow_casting_mode)
        }) {
            continue;
        }
        let entity_layers = layers.copied().unwrap_or_default();
        if !entity_layers.intersects(camera.culling_mask) {
            continue;
        }
        let Some(mesh) = mesh_filter.resolve_mesh(runtime_meshes) else {
            continue;
        };
        let (center, radius) = render_bounding_sphere(&mesh.bounds(), transform, skinned);
        visibility.set(entity.index(), frustum.contains_sphere(center.to_script(), radius));
    }

    for (entity, transform, billboard, layers) in billboards.iter() {
        let entity_layers = layers.copied().unwrap_or_default();
        if !entity_layers.intersects(camera.culling_mask) {
            continue;
        }
        let radius = billboard_bounding_radius(billboard.size.to_glam(), transform.scale().to_glam());
        if frustum.contains_sphere(transform.position(), radius) {
            visibility.set(entity.index(), true);
        }
    }
}

/// Perform 3D frustum and render-layer visibility culling against `world` for
/// script [`CullingParams`].
pub fn cull_3d_entities(world: &World, params: &CullingParams) -> Vec<Entity> {
    let culling_mask = params.culling_mask().value();
    if culling_mask == 0 || !params.view_matrix().is_finite() || !params.projection_matrix().is_finite() {
        return Vec::new();
    }
    let frustum = Frustum::from_view_proj(params.view_matrix() * params.projection_matrix());
    let runtime_meshes = world.get_resource::<RuntimeMeshRegistry>();
    let mut visible = Vec::new();

    world.query_each::<(
        Entity,
        &WorldTransform3D,
        &MeshFilter,
        Option<&MeshRenderer>,
        Option<&RenderLayers>,
        Option<&crate::SkinnedMeshRenderer>,
    ), Active, ()>(|(entity, transform, mesh_filter, mesh_renderer, layers, skinned)| {
        if mesh_renderer.is_some_and(|renderer| {
            !acacia_core::engine::shadow_casting_mode_draws_in_scene(renderer.shadow_casting_mode)
        }) {
            return;
        }
        let entity_layers = layers.copied().unwrap_or_default();
        if !entity_layers.intersects(culling_mask) {
            return;
        }
        let Some(mesh) = mesh_filter.resolve_mesh(runtime_meshes.as_deref()) else {
            return;
        };
        let (center, radius) = render_bounding_sphere(&mesh.bounds(), transform, skinned);
        if frustum.contains_sphere(center.to_script(), radius) {
            visible.push(entity);
        }
    });

    world.query_each::<(Entity, &WorldTransform3D, &BillboardRenderer, Option<&RenderLayers>), Active, ()>(
        |(entity, transform, billboard, layers)| {
            let entity_layers = layers.copied().unwrap_or_default();
            if !entity_layers.intersects(culling_mask) {
                return;
            }
            let radius = billboard_bounding_radius(billboard.size.to_glam(), transform.scale().to_glam());
            if frustum.contains_sphere(transform.position(), radius) {
                visible.push(entity);
            }
        },
    );

    visible
}

#[cfg(test)]
#[path = "tests/systems/mod.rs"]
mod tests;
