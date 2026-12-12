use super::*;
use crate::test_artifacts::Artifacts;
use acacia_mesh::{cube_mesh, encode_mesh, encode_mesh_with_lod_refs, plane_mesh, sphere_mesh};
use std::cell::RefCell;

#[test]
fn hydrates_and_reloads_external_lod_subassets() {
    let base_id = AssetId::new();
    let lod_id = AssetId::subasset(base_id, "lod/0");
    let base = cube_mesh();
    let first_lod = plane_mesh();
    let second_lod = sphere_mesh(8, 4);
    let cache = RefCell::new(HashMap::from([
        (base_id, encode_mesh_with_lod_refs(&base, &[0.5]).unwrap()),
        (lod_id, encode_mesh(&first_lod).unwrap()),
    ]));

    let mut world = World::new();
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    let entity = world.spawn();
    world.add_component(
        entity,
        MeshFilter3D {
            mesh: Handle::new(base_id),
            lod_meshes: Vec::new(),
        },
    );

    assert_eq!(
        hydrate_mesh_assets(&mut world, &Artifacts::new(|id| cache.borrow().get(&id).cloned())),
        1
    );
    let filter = world.get_component::<MeshFilter3D>(entity).unwrap();
    assert_eq!(filter.lod_meshes.len(), 1);
    assert_eq!(filter.lod_meshes[0].id(), lod_id);
    assert_eq!(
        filter.lod_meshes[0].get().unwrap().vertex_count(),
        first_lod.vertex_count()
    );
    drop(filter);

    cache.borrow_mut().insert(lod_id, encode_mesh(&second_lod).unwrap());
    let changed = HashSet::from([base_id, lod_id]);
    assert_eq!(
        rehydrate_mesh_assets(
            &mut world,
            &changed,
            &Artifacts::new(|id| { cache.borrow().get(&id).cloned() })
        ),
        1
    );

    let filter = world.get_component::<MeshFilter3D>(entity).unwrap();
    assert_eq!(filter.lod_meshes.len(), 1);
    assert_eq!(
        filter.lod_meshes[0].get().unwrap().vertex_count(),
        second_lod.vertex_count()
    );
}

#[test]
fn a_mesh_that_does_not_decode_is_handed_back_and_stays_unloaded() {
    let mesh_id = AssetId::new();
    let mut world = World::new();
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    let entity = world.spawn();
    world.add_component(
        entity,
        MeshFilter3D {
            mesh: Handle::new(mesh_id),
            lod_meshes: Vec::new(),
        },
    );
    let artifacts = Artifacts::new(|id| (id == mesh_id).then(|| b"written by an older engine".to_vec()));

    assert_eq!(hydrate_mesh_assets(&mut world, &artifacts), 0);
    assert_eq!(artifacts.undecodable(), [mesh_id]);
    assert!(
        world
            .get_component::<MeshFilter3D>(entity)
            .unwrap()
            .mesh
            .get()
            .is_none()
    );

    let changed = HashSet::from([mesh_id]);
    assert_eq!(rehydrate_mesh_assets(&mut world, &changed, &artifacts), 0);
    assert_eq!(artifacts.undecodable(), [mesh_id, mesh_id], "a reload hears it again");
}
