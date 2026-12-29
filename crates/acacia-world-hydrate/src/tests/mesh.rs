use super::*;
use crate::test_artifacts::Artifacts;
use acacia_mesh::{LodLevel, cube_mesh, encode_mesh, encode_mesh_with_lod_refs, plane_mesh, sphere_mesh};
use std::cell::RefCell;

#[test]
fn hydrates_and_reloads_external_lod_subassets() {
    let base_id = AssetId::new();
    let lod_id = AssetId::subasset(base_id, "lod/0");
    let base = cube_mesh();
    let first_lod = plane_mesh();
    let second_lod = sphere_mesh(8, 4);
    let level = LodLevel {
        mesh: first_lod.clone(),
        screen_threshold: 0.5,
        source_vertices: Vec::new(),
    };
    let cache = RefCell::new(HashMap::from([
        (base_id, encode_mesh_with_lod_refs(&base, &[level]).unwrap()),
        (lod_id, encode_mesh(&first_lod).unwrap()),
    ]));

    let mut world = World::new();
    world.register_component::<MeshFilter>("MeshFilter");
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(Handle::new(base_id)),
    );

    assert_eq!(
        hydrate_mesh_assets(&mut world, &Artifacts::new(|id| cache.borrow().get(&id).cloned())),
        1
    );
    let filter = world.get_component::<MeshFilter>(entity).unwrap();
    assert_eq!(mesh_filter_lod_meshes(&filter).len(), 1);
    assert_eq!(mesh_filter_lod_meshes(&filter)[0].id(), lod_id);
    assert_eq!(
        mesh_filter_lod_meshes(&filter)[0].get().unwrap().vertex_count(),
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

    let filter = world.get_component::<MeshFilter>(entity).unwrap();
    assert_eq!(mesh_filter_lod_meshes(&filter).len(), 1);
    assert_eq!(
        mesh_filter_lod_meshes(&filter)[0].get().unwrap().vertex_count(),
        second_lod.vertex_count()
    );
}

#[test]
fn a_mesh_that_does_not_decode_is_handed_back_and_stays_unloaded() {
    let mesh_id = AssetId::new();
    let mut world = World::new();
    world.register_component::<MeshFilter>("MeshFilter");
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(Handle::new(mesh_id)),
    );
    let artifacts = Artifacts::new(|id| (id == mesh_id).then(|| b"written by an older engine".to_vec()));

    assert_eq!(hydrate_mesh_assets(&mut world, &artifacts), 0);
    assert_eq!(artifacts.undecodable(), [mesh_id]);
    assert!(
        mesh_filter_handle(&world.get_component::<MeshFilter>(entity).unwrap())
            .get()
            .is_none()
    );

    let changed = HashSet::from([mesh_id]);
    assert_eq!(rehydrate_mesh_assets(&mut world, &changed, &artifacts), 0);
    assert_eq!(artifacts.undecodable(), [mesh_id, mesh_id], "a reload hears it again");
}

#[test]
fn hydrates_rehydrates_and_removes_instanced_mesh_renderer_assets() {
    let mesh_id = AssetId::new();
    let cube = cube_mesh();
    let plane = plane_mesh();
    let cache = RefCell::new(HashMap::from([(mesh_id, encode_mesh(&cube).unwrap())]));

    let mut world = World::new();
    world.register_component::<InstancedMeshRenderer>("InstancedMeshRenderer");
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_render3d::engine::instanced_mesh_renderer_from_handle(Handle::new(mesh_id)),
    );

    assert_eq!(
        hydrate_mesh_assets(&mut world, &Artifacts::new(|id| cache.borrow().get(&id).cloned())),
        1
    );
    assert_eq!(
        instanced_mesh_renderer_handle(&world.get_component::<InstancedMeshRenderer>(entity).unwrap())
            .get()
            .unwrap()
            .vertex_count(),
        cube.vertex_count()
    );

    cache.borrow_mut().insert(mesh_id, encode_mesh(&plane).unwrap());
    let changed = HashSet::from([mesh_id]);
    assert_eq!(
        rehydrate_mesh_assets(
            &mut world,
            &changed,
            &Artifacts::new(|id| cache.borrow().get(&id).cloned())
        ),
        1
    );
    assert_eq!(
        instanced_mesh_renderer_handle(&world.get_component::<InstancedMeshRenderer>(entity).unwrap())
            .get()
            .unwrap()
            .vertex_count(),
        plane.vertex_count()
    );

    assert_eq!(remove_mesh_assets(&mut world, &changed), 1);
    assert!(
        instanced_mesh_renderer_handle(&world.get_component::<InstancedMeshRenderer>(entity).unwrap())
            .get()
            .is_none()
    );
}
