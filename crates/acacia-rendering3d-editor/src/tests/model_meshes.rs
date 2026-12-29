use super::*;
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_render3d::components::MaterialId;
use glam::{Quat, Vec3};

fn mesh_world() -> World {
    let mut world = World::new();
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world
}

#[test]
fn a_mesh_node_reads_its_mesh_material_transform_and_shadows() {
    let mut world = mesh_world();
    let (mesh, material) = (AssetId::new(), AssetId::new());
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(Handle::<Mesh>::new(mesh)),
    );
    assert_eq!(read(&world, entity), Err("has no material renderer"));

    world.add_component(
        entity,
        MeshRenderer::default()
            .with_material(MaterialId(material))
            .with_casts_shadows(false),
    );
    assert_eq!(read(&world, entity), Err("has no 3D transform"));

    let transform = acacia_ecs::Transform3D::identity()
        .with_local_position(Vec3::new(1.0, 2.0, 3.0))
        .with_local_rotation(Quat::from_rotation_y(0.5))
        .with_local_scale(Vec3::splat(2.0))
        .to_world();
    world.add_component(entity, transform);
    assert_eq!(
        read(&world, entity),
        Ok(Some(ModelMesh {
            mesh,
            material,
            transform,
            casts_shadows: false,
        }))
    );
}

#[test]
fn a_node_that_draws_no_mesh_reads_none() {
    let mut world = mesh_world();
    let entity = world.spawn();
    assert_eq!(read(&world, entity), Ok(None));
}
