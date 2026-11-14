use super::*;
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
        hydrate_mesh_assets(&mut world, |id| cache.borrow().get(&id).cloned()),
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

    cache
        .borrow_mut()
        .insert(lod_id, encode_mesh(&second_lod).unwrap());
    let changed = HashSet::from([base_id, lod_id]);
    assert_eq!(
        rehydrate_mesh_assets(&mut world, &changed, |id| {
            cache.borrow().get(&id).cloned()
        }),
        1
    );

    let filter = world.get_component::<MeshFilter3D>(entity).unwrap();
    assert_eq!(filter.lod_meshes.len(), 1);
    assert_eq!(
        filter.lod_meshes[0].get().unwrap().vertex_count(),
        second_lod.vertex_count()
    );
}
