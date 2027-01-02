use acacia_app::RenderLayerMask;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Aabb3D, AssetId, AssetState, Vector3};
use acacia_ecs::{RenderLayers, WorldTransform3D};
use acacia_loader::{AssetServer, Handle};
use acacia_mesh::Mesh;
use glam::{Quat, Vec3};

use crate::camera_lens::CameraLens;
use crate::camera3d::{Camera3D, Projection};
use crate::systems::server_mesh_handle;
use crate::visibility::{VisibilityBitset3D, bounding_sphere};

fn make_camera() -> Camera3D {
    Camera3D {
        projection: Projection {
            aspect: 1.0,
            ..Projection::default()
        },
        lens: CameraLens::default()
            .with_field_of_view(std::f32::consts::FRAC_PI_2)
            .with_near_clip(0.1)
            .with_far_clip(100.0),
        ..Default::default()
    }
}

fn make_unit_mesh_handle() -> Handle<Mesh> {
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]],
        bounds: Aabb3D::new(Vector3::splat(-1.0), Vector3::splat(1.0)),
        ..Default::default()
    });
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, mesh);
    handle
}

#[test]
fn server_mesh_handle_answers_the_server_handle_for_a_node_handle() {
    let server = AssetServer::new();
    let id = AssetId::new();
    let server_handle = server.load::<Mesh>(id);
    assert_eq!(server_handle.state(), AssetState::Failed);

    let node_handle = Handle::<Mesh>::new(id);
    assert_eq!(node_handle.state(), AssetState::NotLoaded);

    let node_handle = server_mesh_handle(&server, &node_handle).expect("the server holds a handle for the id");

    assert_eq!(node_handle.state(), AssetState::Failed);
    assert!(acacia_loader::engine::handle_error(&node_handle).is_some());
}

#[test]
fn server_mesh_handle_leaves_a_loaded_a_nil_and_an_unknown_handle_as_they_are() {
    let server = AssetServer::new();
    assert!(server_mesh_handle(&server, &Handle::<Mesh>::new(AssetId::NIL)).is_none());
    assert!(
        server_mesh_handle(&server, &Handle::<Mesh>::new(AssetId::new())).is_none(),
        "the server holds no handle and its catalog no entry"
    );

    let loaded = make_unit_mesh_handle();
    let _held = server.load::<Mesh>(loaded.id());
    assert!(
        server_mesh_handle(&server, &loaded).is_none(),
        "a handle that has loaded is kept over the server's"
    );
}

#[test]
fn cull_visible_entity() {
    let camera = make_camera();
    let cam_transform = WorldTransform3D::identity();
    let frustum = camera.frustum(&cam_transform);

    let entity_transform = acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 5.0), Quat::IDENTITY, Vec3::ONE);
    let mesh_handle = make_unit_mesh_handle();
    let mesh = mesh_handle.get().unwrap();
    let (center, radius) = bounding_sphere(&mesh.bounds(), &entity_transform);

    let mut vis = VisibilityBitset3D::new();
    vis.set(0, frustum.contains_sphere(center.to_script(), radius));
    assert!(vis.test(0), "entity in front of camera should be visible");
}

#[test]
fn cull_entity_behind_camera() {
    let camera = make_camera();
    let cam_transform = WorldTransform3D::identity();
    let frustum = camera.frustum(&cam_transform);

    let entity_transform =
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -50.0), Quat::IDENTITY, Vec3::ONE);
    let mesh_handle = make_unit_mesh_handle();
    let mesh = mesh_handle.get().unwrap();
    let (center, radius) = bounding_sphere(&mesh.bounds(), &entity_transform);

    let mut vis = VisibilityBitset3D::new();
    vis.set(0, frustum.contains_sphere(center.to_script(), radius));
    assert!(!vis.test(0), "entity behind camera should not be visible");
}

#[test]
fn cull_entity_beyond_far_plane() {
    let camera = make_camera();
    let cam_transform = WorldTransform3D::identity();
    let frustum = camera.frustum(&cam_transform);

    let entity_transform =
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -200.0), Quat::IDENTITY, Vec3::ONE);
    let mesh_handle = make_unit_mesh_handle();
    let mesh = mesh_handle.get().unwrap();
    let (center, radius) = bounding_sphere(&mesh.bounds(), &entity_transform);

    let mut vis = VisibilityBitset3D::new();
    vis.set(0, frustum.contains_sphere(center.to_script(), radius));
    assert!(!vis.test(0), "entity beyond far plane should not be visible");
}

#[test]
fn cull_entity_far_left() {
    let camera = make_camera();
    let cam_transform = WorldTransform3D::identity();
    let frustum = camera.frustum(&cam_transform);

    let entity_transform =
        acacia_ecs::engine::world_transform_3d(Vec3::new(-1000.0, 0.0, -5.0), Quat::IDENTITY, Vec3::ONE);
    let mesh_handle = make_unit_mesh_handle();
    let mesh = mesh_handle.get().unwrap();
    let (center, radius) = bounding_sphere(&mesh.bounds(), &entity_transform);

    let mut vis = VisibilityBitset3D::new();
    vis.set(0, frustum.contains_sphere(center.to_script(), radius));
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
        projection: Projection {
            aspect: 1.0,
            ..Projection::default()
        },
        lens: CameraLens::default()
            .with_field_of_view(std::f32::consts::FRAC_PI_2)
            .with_near_clip(0.1)
            .with_far_clip(100.0),
        priority: 0,
        ..Default::default()
    };

    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(entity, WorldTransform3D::identity());
    world.set_component_enabled::<Camera3D>(entity, false);
    let selected = crate::main_camera_3d(&world);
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
        (&cam_low, WorldTransform3D::identity()),
        (&cam_high, WorldTransform3D::identity()),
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
    let cam_transform = WorldTransform3D::identity();
    let frustum = camera.frustum(&cam_transform);

    let entity_transform = acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -5.0), Quat::IDENTITY, Vec3::ONE);
    let mesh_handle = make_unit_mesh_handle();
    let mesh = mesh_handle.get().unwrap();
    let (center, radius) = bounding_sphere(&mesh.bounds(), &entity_transform);
    let layers = RenderLayers(0b0100);

    let mut vis = VisibilityBitset3D::new();
    if layers.intersects(camera.culling_mask) {
        vis.set(0, frustum.contains_sphere(center.to_script(), radius));
    }
    assert!(!vis.test(0), "masked layer should not be visible");
}

fn cull_world() -> (acacia_ecs::World, acacia_core::Entity, acacia_core::Entity) {
    use crate::components::MeshFilter;

    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.insert_resource(VisibilityBitset3D::new());
    let camera = world.spawn();
    world.add_component(camera, make_camera());
    world.add_component(camera, WorldTransform3D::identity());
    let renderable = world.spawn();
    world.add_component(
        renderable,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 5.0), Quat::IDENTITY, Vec3::ONE),
    );
    world.add_component(renderable, MeshFilter::from_asset_handle(make_unit_mesh_handle()));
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
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 200.0), Quat::IDENTITY, Vec3::ONE),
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
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 5.0), Quat::IDENTITY, Vec3::ONE),
    );
    world.add_component(inside, BillboardRenderer::default());

    let outside = world.spawn();
    world.add_component(
        outside,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -50.0), Quat::IDENTITY, Vec3::ONE),
    );
    world.add_component(outside, BillboardRenderer::default());

    let masked = world.spawn();
    world.add_component(
        masked,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 5.0), Quat::IDENTITY, Vec3::ONE),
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
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 200.0), Quat::IDENTITY, Vec3::ONE),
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

#[test]
fn script_cull_3d_entities_filters_by_frustum_layers_and_activity() {
    use crate::components::{BillboardRenderer, MeshFilter};
    use acacia_render::{CameraRenderers, CameraSourceKind, CullingParams};

    let mut app = acacia_app::App::new();
    app.add_plugin(crate::RenderPlugin3D);
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<RenderLayers>("RenderLayers");

    let camera = make_camera();
    let cam_tx = WorldTransform3D::identity();
    let view = camera.view_matrix(&cam_tx).to_glam();
    let proj = camera.projection_matrix().to_glam();

    let visible_mesh = app.world.spawn();
    app.world.add_component(
        visible_mesh,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 5.0), Quat::IDENTITY, Vec3::ONE),
    );
    app.world
        .add_component(visible_mesh, MeshFilter::from_asset_handle(make_unit_mesh_handle()));
    app.world.add_component(visible_mesh, RenderLayers(0b0001));

    let behind_mesh = app.world.spawn();
    app.world.add_component(
        behind_mesh,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -50.0), Quat::IDENTITY, Vec3::ONE),
    );
    app.world
        .add_component(behind_mesh, MeshFilter::from_asset_handle(make_unit_mesh_handle()));

    let masked_billboard = app.world.spawn();
    app.world.add_component(
        masked_billboard,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 5.0), Quat::IDENTITY, Vec3::ONE),
    );
    app.world.add_component(masked_billboard, BillboardRenderer::default());
    app.world.add_component(masked_billboard, RenderLayers(0b0010));

    let inactive_mesh = app.world.spawn();
    app.world.add_component(
        inactive_mesh,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 5.0), Quat::IDENTITY, Vec3::ONE),
    );
    app.world
        .add_component(inactive_mesh, MeshFilter::from_asset_handle(make_unit_mesh_handle()));
    app.world.set_active(inactive_mesh, false);

    let all_results = app.world.resource::<CameraRenderers>().cull(
        &app.world,
        &CullingParams::new(view.to_script(), proj.to_script()).with_kind(CameraSourceKind::Camera3D),
    );
    assert!(all_results.is_visible(visible_mesh));
    assert!(all_results.is_visible(masked_billboard));
    assert!(!all_results.is_visible(behind_mesh));
    assert!(!all_results.is_visible(inactive_mesh));

    let layer0_only = app.world.resource::<CameraRenderers>().cull(
        &app.world,
        &CullingParams::new(view.to_script(), proj.to_script())
            .with_kind(CameraSourceKind::Camera3D)
            .with_culling_mask(RenderLayerMask::new(0b0001)),
    );
    assert!(layer0_only.is_visible(visible_mesh));
    assert!(!layer0_only.is_visible(masked_billboard));
}

#[test]
fn shadows_only_mesh_is_excluded_from_frustum_cull_and_script_cull() {
    use crate::components::MeshRenderer;
    use acacia_core::ShadowCastingMode;
    use acacia_render::{CameraRenderers, CameraSourceKind, CullingParams};

    let (mut world, camera, renderable) = cull_world();
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.add_component(
        renderable,
        MeshRenderer::default().with_shadow_casting_mode(ShadowCastingMode::ShadowsOnly),
    );

    run_cull(&mut world);
    assert!(
        !world.resource::<VisibilityBitset3D>().test(renderable.index()),
        "ShadowsOnly entity must not be marked visible by frustum_cull_system"
    );

    let cam = world.get_component::<Camera3D>(camera).unwrap().clone();
    let cam_tx = *world.get_component::<WorldTransform3D>(camera).unwrap();
    let params =
        CullingParams::new(cam.view_matrix(&cam_tx), cam.projection_matrix()).with_kind(CameraSourceKind::Camera3D);
    let mut renderers = CameraRenderers::default();
    renderers.register_kind_culler(CameraSourceKind::Camera3D, crate::systems::cull_3d_entities);
    assert!(
        !renderers.cull(&world, &params).is_visible(renderable),
        "ShadowsOnly entity must not appear in cull_3d_entities"
    );

    // Switching back to On restores visibility in both paths.
    world
        .get_component_mut::<MeshRenderer>(renderable)
        .unwrap()
        .set_shadow_casting_mode(ShadowCastingMode::On);
    run_cull(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(renderable.index()));
    assert!(renderers.cull(&world, &params).is_visible(renderable));
}
