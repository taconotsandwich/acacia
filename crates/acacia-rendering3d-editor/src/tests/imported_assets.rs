use super::*;

/// A world holding the renderer components and the material store the
/// placeholders write into.
fn preview_world() -> World {
    let mut world = World::new();
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.insert_resource(MaterialStore::new());
    world
}

#[test]
fn unresolved_renderers_get_preview_placeholder_geometry() {
    let mut world = preview_world();
    let entity = world.spawn();
    let material = MaterialId(AssetId::new());
    world.add_component(
        entity,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );

    inject_placeholder_geometry(&mut world);

    let filter = world
        .get_component::<MeshFilter3D>(entity)
        .expect("placeholder mesh filter should be added");
    assert!(filter.mesh.get().is_some());
    let store = world
        .get_resource::<MaterialStore>()
        .expect("the world has a material store");
    assert!(store.contains(material));
}

#[test]
fn unresolved_skinned_renderers_lose_the_skinned_marker() {
    let mut world = preview_world();
    let entity = world.spawn();
    let material = MaterialId(AssetId::new());
    world.add_component(
        entity,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    world.add_component(entity, SkinnedMeshRenderer3D::default());

    inject_placeholder_geometry(&mut world);

    // Draw-list collection sends anything carrying `SkinnedMeshRenderer3D` down
    // the skinned path only, and that path drops the entity unless the skin's
    // influences match the mesh vertex for vertex. The placeholder cube never
    // will, so leaving the marker on would make the entity vanish instead of
    // standing in.
    assert!(
        world
            .get_component::<SkinnedMeshRenderer3D>(entity)
            .is_none()
    );
    let filter = world
        .get_component::<MeshFilter3D>(entity)
        .expect("placeholder mesh filter should be added");
    assert!(filter.mesh.get().is_some());
}
