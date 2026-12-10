use acacia_core::{Aabb3D, AssetId, AssetState};
use acacia_ecs::{GlobalTransform3D, RenderLayers};
use acacia_loader::{AssetServer, Handle};
use acacia_mesh::{Mesh, MeshVertexAttributes};
use glam::{Quat, Vec3};

use crate::camera3d::{Camera3D, Projection};
use crate::systems::sync_mesh_handle;
use crate::visibility::{VisibilityBitset3D, bounding_sphere};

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
        vertex_format: MeshVertexAttributes::Position,
        bounds: Aabb3D::new(Vec3::splat(-1.0), Vec3::splat(1.0)),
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
    assert_eq!(server_handle.state(), AssetState::Failed);

    let mut node_handle = Handle::<Mesh>::new(id);
    assert_eq!(node_handle.state(), AssetState::NotLoaded);

    sync_mesh_handle(&server, &mut node_handle);

    assert_eq!(node_handle.state(), AssetState::Failed);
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
    assert!(!vis.test(0), "entity beyond far plane should not be visible");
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
        ..Default::default()
    };

    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(entity, GlobalTransform3D::identity());
    world.set_component_enabled::<Camera3D>(entity, false);
    let selected = crate::main_camera3d(&world);
    assert!(selected.is_none(), "disabled camera should not be selected");
}

#[test]
fn highest_priority_camera_selected() {
    let cam_low = Camera3D {
        priority: 0,
        ..make_camera()
    };
    let cam_high = Camera3D {
        priority: 10,
        ..make_camera()
    };

    let cameras = [
        (&cam_low, GlobalTransform3D::identity()),
        (&cam_high, GlobalTransform3D::identity()),
    ];
    let selected = cameras.iter().max_by_key(|(c, _)| c.priority);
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
    let layers = RenderLayers(0b0100);

    let mut vis = VisibilityBitset3D::new();
    if layers.intersects(camera.culling_mask) {
        vis.set(0, frustum.contains_sphere(center, radius));
    }
    assert!(!vis.test(0), "masked layer should not be visible");
}

fn cull_world() -> (acacia_ecs::World, acacia_core::Entity, acacia_core::Entity) {
    use crate::components::MeshFilter3D;

    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.insert_resource(VisibilityBitset3D::new());
    let camera = world.spawn();
    world.add_component(camera, make_camera());
    world.add_component(camera, GlobalTransform3D::identity());
    let renderable = world.spawn();
    world.add_component(
        renderable,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        renderable,
        MeshFilter3D {
            mesh: make_unit_mesh_handle(),
            lod_meshes: Vec::new(),
        },
    );
    (world, camera, renderable)
}

fn run_cull(world: &mut acacia_ecs::World) {
    use acacia_ecs::{IntoSystem, System};

    let mut system = crate::systems::frustum_cull_system.into_system();
    system.initialize(world);
    system.run(world);
}

#[test]
fn cull_marks_inactive_renderables_invisible() {
    let (mut world, _, renderable) = cull_world();
    run_cull(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(renderable.index()));

    world.set_active(renderable, false);
    run_cull(&mut world);
    assert!(!world.resource::<VisibilityBitset3D>().test(renderable.index()));
}

#[test]
fn cull_without_an_active_camera_leaves_nothing_visible() {
    let (mut world, camera, renderable) = cull_world();
    run_cull(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(renderable.index()));

    world.set_active(camera, false);
    run_cull(&mut world);
    assert!(!world.resource::<VisibilityBitset3D>().test(renderable.index()));
}

#[test]
fn cull_reads_the_exclusive_camera_over_a_higher_priority_one() {
    let (mut world, camera, renderable) = cull_world();
    // Past the renderable and facing away from it, so it sees nothing.
    let ahead = world.spawn();
    world.add_component(
        ahead,
        Camera3D {
            priority: 9,
            ..make_camera()
        },
    );
    world.add_component(
        ahead,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 200.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    run_cull(&mut world);
    assert!(!world.resource::<VisibilityBitset3D>().test(renderable.index()));

    world.insert_resource(crate::ExclusiveCamera3D(camera));
    run_cull(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(renderable.index()));
}

#[test]
fn cull_marks_billboards_inside_main_view_visible_and_culls_outside_or_masked() {
    use crate::components::BillboardRenderer;

    let (mut world, camera, _) = cull_world();
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<RenderLayers>("RenderLayers");
    world.get_component_mut::<Camera3D>(camera).unwrap().culling_mask = 0b0011;

    let inside = world.spawn();
    world.add_component(
        inside,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(inside, BillboardRenderer::default());

    let outside = world.spawn();
    world.add_component(
        outside,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, -50.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(outside, BillboardRenderer::default());

    let masked = world.spawn();
    world.add_component(
        masked,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(masked, BillboardRenderer::default());
    world.add_component(masked, RenderLayers(0b0100));

    run_cull(&mut world);
    let vis = world.resource::<VisibilityBitset3D>();
    assert!(vis.test(inside.index()), "billboard inside main view should be visible");
    assert!(
        !vis.test(outside.index()),
        "billboard behind main view should be culled"
    );
    assert!(
        !vis.test(masked.index()),
        "billboard outside camera culling_mask should be culled"
    );
    drop(vis);

    world.set_active(inside, false);
    run_cull(&mut world);
    assert!(
        !world.resource::<VisibilityBitset3D>().test(inside.index()),
        "inactive billboard should be culled"
    );
}

#[test]
fn cull_selects_main_base_camera_over_higher_priority_overlay() {
    use acacia_render::camera::CameraRenderType;

    let (mut world, _, renderable) = cull_world();
    let overlay = world.spawn();
    world.add_component(
        overlay,
        Camera3D {
            priority: 100,
            render_type: CameraRenderType::Overlay,
            culling_mask: 2,
            ..make_camera()
        },
    );
    world.add_component(
        overlay,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 200.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    run_cull(&mut world);
    assert!(
        world.resource::<VisibilityBitset3D>().test(renderable.index()),
        "overlay cameras must not steal main-view CPU frustum culling"
    );
}

#[test]
fn cull_falls_back_to_overlay_camera_when_no_base_camera_exists() {
    use acacia_render::camera::CameraRenderType;

    let (mut world, camera, renderable) = cull_world();
    world.get_component_mut::<Camera3D>(camera).unwrap().render_type = CameraRenderType::Overlay;
    run_cull(&mut world);
    assert!(
        world.resource::<VisibilityBitset3D>().test(renderable.index()),
        "retained-default overlay-only worlds must keep CPU frustum culling"
    );
}
