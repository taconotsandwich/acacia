use super::*;
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_render3d::components::MaterialId;
use glam::{Quat, Vec3};

fn mesh_world() -> World {
    let mut world = World::new();
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world
}

#[test]
fn a_mesh_node_reads_its_mesh_material_transform_and_shadows() {
    let mut world = mesh_world();
    let (mesh, material) = (AssetId::new(), AssetId::new());
    let entity = world.spawn();
    world.add_component(
        entity,
        MeshFilter3D {
            mesh: Handle::<Mesh>::new(mesh),
            lod_meshes: Vec::new(),
        },
    );
    assert_eq!(read(&world, entity), Err("has no material renderer"));

    world.add_component(
        entity,
        MeshRenderer3D {
            material: MaterialId(material),
            casts_shadows: false,
            ..Default::default()
        },
    );
    assert_eq!(read(&world, entity), Err("has no 3D transform"));

    let transform = GlobalTransform3D {
        position: Vec3::new(1.0, 2.0, 3.0),
        rotation: Quat::from_rotation_y(0.5),
        scale: Vec3::splat(2.0),
    };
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
