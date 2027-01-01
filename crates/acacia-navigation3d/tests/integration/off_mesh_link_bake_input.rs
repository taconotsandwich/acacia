//! [`NavMeshBuilder3D::add_off_mesh_links_from_world`] must collect ECS-
//! authored [`OffMeshLink`] components from a live world so they survive
//! into the baked navmesh.

use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use acacia_ecs::world::World;
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::area::NavAreaId;
use acacia_navigation3d::bake::{BakeSurface, NavMeshBakeSettings3D, NavMeshBuilder3D};
use acacia_navigation3d::{NavMesh3D, OffMeshLink};
use glam::Vec3;

#[test]
fn add_off_mesh_links_from_world_picks_up_components() {
    let mut world = World::new();
    world.register_component::<OffMeshLink>("OffMeshLink");
    let entity = world.spawn();
    world.add_component(
        entity,
        OffMeshLink::default()
            .with_start(Vector3::new(0.0, 0.0, 0.0))
            .unwrap()
            .with_end(Vector3::new(5.0, 0.0, 0.0))
            .unwrap()
            .with_bidirectional(false)
            .with_area(NavAreaId::JUMP)
            .with_width(0.5)
            .unwrap()
            .with_tag("jump".to_string()),
    );

    let mesh = bake_links_from(&world);

    assert_eq!(
        mesh.off_mesh_links().len(),
        1,
        "expected 1 off-mesh link, got {}",
        mesh.off_mesh_links().len()
    );
    assert_eq!(mesh.off_mesh_links()[0].tag(), "jump");
    assert_eq!(mesh.off_mesh_links()[0].start(), Vector3::new(0.0, 0.0, 0.0));
    assert_eq!(mesh.off_mesh_links()[0].end(), Vector3::new(5.0, 0.0, 0.0));
}

#[test]
fn add_off_mesh_links_from_world_with_no_components_is_noop() {
    let world = World::new();
    let mut builder = NavMeshBuilder3D::new();
    acacia_navigation3d::engine::builder_add_off_mesh_links_from_world(&mut builder, &world);
    // Smoke test: builder still functional.
    let v0 = Vec3::new(0.0, 0.0, 0.0);
    let v1 = Vec3::new(1.0, 0.0, 0.0);
    let v2 = Vec3::new(1.0, 0.0, 1.0);
    builder.add_surface(BakeSurface::new(
        vec![v0.to_script(), v1.to_script(), v2.to_script()],
        vec![0, 1, 2],
    ));
    let settings = NavMeshBakeSettings3D::default();
    let result = acacia_navigation3d::engine::builder_bake(&builder, &AgentType::default(), &settings);
    assert!(result.is_ok(), "bake without links should still succeed");
}

#[test]
fn add_off_mesh_links_from_world_skips_inactive_links() {
    let mut world = World::new();
    world.register_component::<OffMeshLink>("OffMeshLink");
    for tag in ["active", "inactive"] {
        let entity = world.spawn();
        world.add_component(
            entity,
            OffMeshLink::default()
                .with_start(Vector3::ZERO)
                .unwrap()
                .with_end(Vector3::new(5.0, 0.0, 0.0))
                .unwrap()
                .with_bidirectional(false)
                .with_area(NavAreaId::JUMP)
                .with_width(0.5)
                .unwrap()
                .with_tag(tag.to_string()),
        );
        world.set_active(entity, tag == "active");
    }

    let mesh = bake_links_from(&world);

    let tags: Vec<_> = mesh.off_mesh_links().iter().map(|link| link.tag()).collect();
    assert_eq!(tags, ["active"]);
}

/// Bake a small quad far from the links, with the links `world` authors.
fn bake_links_from(world: &World) -> NavMesh3D {
    let mut builder = NavMeshBuilder3D::new();
    acacia_navigation3d::engine::builder_add_off_mesh_links_from_world(&mut builder, world);

    // A small quad surface far from the link.
    let v0 = Vec3::new(-1.0, 0.0, -1.0);
    let v1 = Vec3::new(1.0, 0.0, -1.0);
    let v2 = Vec3::new(1.0, 0.0, 1.0);
    let v3 = Vec3::new(-1.0, 0.0, 1.0);
    builder.add_surface(BakeSurface::new(
        vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        // Upward-facing winding in glam's right-handed coordinate system.
        vec![0, 2, 1, 0, 3, 2],
    ));

    let settings = NavMeshBakeSettings3D::default()
        .with_cell_size(0.5)
        .unwrap()
        .with_min_region_area(4)
        .with_merge_region_area(8);
    acacia_navigation3d::engine::builder_bake(&builder, &AgentType::default(), &settings).expect("bake should succeed")
}
