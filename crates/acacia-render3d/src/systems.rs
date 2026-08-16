use acacia_core::Entity;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::Active;
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::Layers;
use acacia_loader::{AssetServer, HandleState};

use crate::camera3d::Camera3D;
use crate::components::MeshFilter3D;
use crate::visibility::{bounding_sphere, VisibilityBitset3D};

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
    if id == acacia_core::AssetId::NIL || handle.state() == HandleState::Loaded {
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

/// Frustum culling system. Runs in PreRender after transform propagation.
///
/// Finds the highest-priority enabled camera, extracts its frustum, then tests
/// each renderable entity's bounding sphere against the frustum. Results are
/// written to the `VisibilityBitset3D` resource -- one bit per entity index.
pub fn frustum_cull_system(
    cameras: Query<'_, (&Camera3D, &GlobalTransform3D), Active>,
    renderables: Query<'_, (Entity, &GlobalTransform3D, &MeshFilter3D, Option<&Layers>), Active>,
    mut visibility: ResMut<VisibilityBitset3D>,
) {
    let Some((camera, cam_transform)) = cameras
        .iter()
        .filter(|(c, _)| c.enabled)
        .max_by_key(|(c, _)| c.priority)
    else {
        return;
    };

    let frustum = camera.frustum(cam_transform);
    visibility.clear();

    for (entity, transform, mesh_filter, layers) in renderables.iter() {
        let entity_layers = layers.copied().unwrap_or_default();
        if !entity_layers.intersects(camera.culling_mask) {
            continue;
        }
        let Some(mesh) = mesh_filter.mesh.get() else {
            continue;
        };
        let (center, radius) = bounding_sphere(&mesh.bounds, transform);
        visibility.set(entity.index(), frustum.contains_sphere(center, radius));
    }
}

#[cfg(test)]
mod tests {
    use acacia_core::AssetId;
    use acacia_ecs::{GlobalTransform3D, Layers};
    use acacia_loader::{AssetServer, Handle, HandleState};
    use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
    use glam::{Quat, Vec3};

    use crate::camera3d::{Camera3D, Projection};
    use crate::systems::sync_mesh_handle;
    use crate::visibility::{bounding_sphere, VisibilityBitset3D};

    fn make_camera() -> Camera3D {
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_2,
                aspect: 1.0,
                near: 0.1,
                far: 100.0,
            },
            ..Default::default()
        }
    }

    fn make_unit_mesh_handle() -> Handle<Mesh> {
        let mesh = Mesh {
            positions: vec![[-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]],
            normals: vec![],
            uvs: vec![],
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![],
            vertex_format: VertexFormat::Position,
            bounds: BoundingBox {
                min: [-1.0, -1.0, -1.0],
                max: [1.0, 1.0, 1.0],
            },
            lods: Vec::new(),
        };
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(mesh);
        handle
    }

    #[test]
    fn sync_mesh_handle_replaces_node_handle_with_server_handle() {
        let server = AssetServer::new();
        let id = AssetId::new();
        let server_handle = server.load::<Mesh>(id);
        assert_eq!(server_handle.state(), HandleState::Failed);

        let mut node_handle = Handle::<Mesh>::new(id);
        assert_eq!(node_handle.state(), HandleState::NotLoaded);

        sync_mesh_handle(&server, &mut node_handle);

        assert_eq!(node_handle.state(), HandleState::Failed);
        assert!(node_handle.error().is_some());
    }

    #[test]
    fn cull_visible_entity() {
        let camera = make_camera();
        let cam_transform = GlobalTransform3D::identity();
        let frustum = camera.frustum(&cam_transform);

        let entity_transform = GlobalTransform3D {
            // +Z is in front of the camera under the node-forward convention.
            position: Vec3::new(0.0, 0.0, 5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        let mesh_handle = make_unit_mesh_handle();
        let mesh = mesh_handle.get().unwrap();
        let (center, radius) = bounding_sphere(&mesh.bounds, &entity_transform);

        let mut vis = VisibilityBitset3D::new();
        vis.set(0, frustum.contains_sphere(center, radius));
        assert!(vis.test(0), "entity in front of camera should be visible");
    }

    #[test]
    fn cull_entity_behind_camera() {
        let camera = make_camera();
        let cam_transform = GlobalTransform3D::identity();
        let frustum = camera.frustum(&cam_transform);

        let entity_transform = GlobalTransform3D {
            // -Z is behind the camera under the node-forward convention.
            position: Vec3::new(0.0, 0.0, -50.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        let mesh_handle = make_unit_mesh_handle();
        let mesh = mesh_handle.get().unwrap();
        let (center, radius) = bounding_sphere(&mesh.bounds, &entity_transform);

        let mut vis = VisibilityBitset3D::new();
        vis.set(0, frustum.contains_sphere(center, radius));
        assert!(!vis.test(0), "entity behind camera should not be visible");
    }

    #[test]
    fn cull_entity_beyond_far_plane() {
        let camera = make_camera();
        let cam_transform = GlobalTransform3D::identity();
        let frustum = camera.frustum(&cam_transform);

        let entity_transform = GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, -200.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        let mesh_handle = make_unit_mesh_handle();
        let mesh = mesh_handle.get().unwrap();
        let (center, radius) = bounding_sphere(&mesh.bounds, &entity_transform);

        let mut vis = VisibilityBitset3D::new();
        vis.set(0, frustum.contains_sphere(center, radius));
        assert!(
            !vis.test(0),
            "entity beyond far plane should not be visible"
        );
    }

    #[test]
    fn cull_entity_far_left() {
        let camera = make_camera();
        let cam_transform = GlobalTransform3D::identity();
        let frustum = camera.frustum(&cam_transform);

        let entity_transform = GlobalTransform3D {
            position: Vec3::new(-1000.0, 0.0, -5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        let mesh_handle = make_unit_mesh_handle();
        let mesh = mesh_handle.get().unwrap();
        let (center, radius) = bounding_sphere(&mesh.bounds, &entity_transform);

        let mut vis = VisibilityBitset3D::new();
        vis.set(0, frustum.contains_sphere(center, radius));
        assert!(!vis.test(0), "entity far to the left should not be visible");
    }

    #[test]
    fn cull_unloaded_mesh_skipped() {
        let handle: Handle<Mesh> = Handle::new(AssetId::new());
        assert!(handle.get().is_none(), "unloaded mesh should return None");
    }

    #[test]
    fn disabled_camera_not_selected() {
        let camera = Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_2,
                aspect: 1.0,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: false,
            ..Default::default()
        };

        let cameras = [(camera, GlobalTransform3D::identity())];
        let selected = cameras
            .iter()
            .filter(|(c, _)| c.enabled)
            .max_by_key(|(c, _)| c.priority);
        assert!(selected.is_none(), "disabled camera should not be selected");
    }

    #[test]
    fn highest_priority_camera_selected() {
        let cam_low = Camera3D {
            priority: 0,
            enabled: true,
            ..make_camera()
        };
        let cam_high = Camera3D {
            priority: 10,
            enabled: true,
            ..make_camera()
        };

        let cameras = [
            (&cam_low, GlobalTransform3D::identity()),
            (&cam_high, GlobalTransform3D::identity()),
        ];
        let selected = cameras
            .iter()
            .filter(|(c, _)| c.enabled)
            .max_by_key(|(c, _)| c.priority);
        assert_eq!(selected.unwrap().0.priority, 10);
    }

    #[test]
    fn culling_mask_rejects_non_intersecting_layers() {
        let camera = Camera3D {
            culling_mask: 0b0010,
            ..make_camera()
        };
        let cam_transform = GlobalTransform3D::identity();
        let frustum = camera.frustum(&cam_transform);

        let entity_transform = GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, -5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        let mesh_handle = make_unit_mesh_handle();
        let mesh = mesh_handle.get().unwrap();
        let (center, radius) = bounding_sphere(&mesh.bounds, &entity_transform);
        let layers = Layers(0b0100);

        let mut vis = VisibilityBitset3D::new();
        if layers.intersects(camera.culling_mask) {
            vis.set(0, frustum.contains_sphere(center, radius));
        }
        assert!(!vis.test(0), "masked layer should not be visible");
    }
}
