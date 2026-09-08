use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_loader::{AssetServer, HandleState, Text, TextLoader};

use super::support::TestCatalog;
use crate::assets::{
    asset_path, dependency_at, dependency_count, dependent_at, dependent_count, resident_count,
    type_name_for_id, AssetOpError,
};

#[test]
fn asset_catalog_inspection_returns_path_dependencies_and_dependents() {
    let id = AssetId::new();
    let dependency_id = AssetId::new();

    let mut world = World::new();
    let mut server = AssetServer::new();
    server.add_catalog(
        TestCatalog::new()
            .with_entry(id, "project://assets/texts/story.txt", vec![dependency_id])
            .with_entry(
                dependency_id,
                "project://assets/texts/dependency.txt",
                Vec::new(),
            ),
    );
    world.insert_resource(server);

    assert_eq!(
        asset_path(&world, id).unwrap(),
        "project://assets/texts/story.txt"
    );
    assert_eq!(type_name_for_id(&world, id).unwrap(), Text::TYPE_NAME);

    assert_eq!(dependency_count(&world, id).unwrap(), 1);
    assert_eq!(dependency_at(&world, id, 0).unwrap(), dependency_id);
    assert!(matches!(
        dependency_at(&world, id, 1),
        Err(AssetOpError::InvalidDependencyIndex)
    ));

    assert_eq!(dependent_count(&world, dependency_id).unwrap(), 1);
    assert_eq!(dependent_at(&world, dependency_id, 0).unwrap(), id);
    assert!(matches!(
        dependent_at(&world, dependency_id, 1),
        Err(AssetOpError::InvalidDependentIndex)
    ));
}

#[test]
fn an_unknown_asset_id_is_not_in_the_catalog() {
    let mut world = World::new();
    world.insert_resource(AssetServer::new());

    let id = AssetId::new();
    assert!(matches!(
        asset_path(&world, id),
        Err(AssetOpError::AssetIdNotFound(missing)) if missing == id
    ));
    assert!(matches!(
        type_name_for_id(&world, id),
        Err(AssetOpError::AssetIdNotFound(missing)) if missing == id
    ));
}

#[test]
fn a_world_without_a_server_answers_no_asset_server() {
    let world = World::new();
    assert!(matches!(
        resident_count(&world, Text::TYPE_NAME),
        Err(AssetOpError::NoAssetServer)
    ));
}

#[test]
fn asset_resident_count_rises_on_load_and_falls_on_release() {
    let mut world = World::new();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    // Three resident Text assets, created as anonymous (no catalog) assets the
    // same way Mesh.Create mints script meshes: load_from_bytes records the
    // type even without a catalog entry.
    let ids: Vec<AssetId> = (0..3).map(|_| AssetId::new()).collect();
    for id in &ids {
        let handle = server.load_from_bytes::<Text>(*id, b"x");
        assert_eq!(handle.state(), HandleState::Loaded);
    }
    world.insert_resource(server);

    // Count rose by exactly the number created.
    assert_eq!(resident_count(&world, Text::TYPE_NAME).unwrap(), 3);

    // Releasing one drops the resident count by one (load_records is kept in
    // lockstep with the live handle map).
    assert!(world.resource::<AssetServer>().release(ids[0]));
    assert_eq!(resident_count(&world, Text::TYPE_NAME).unwrap(), 2);

    // A type with no resident assets reports zero, not an error.
    assert_eq!(resident_count(&world, "acacia.mesh.mesh").unwrap(), 0);
}

#[test]
fn catalog_keys_resolve_without_loading_and_follow_catalog_replacements() {
    let mut world = World::new();
    let mut server = AssetServer::new();
    let first = AssetId::new();
    let replacement = AssetId::new();
    let subasset = AssetId::new();
    let key = "project://assets/story.txt";
    let subkey = "project://assets/hero.png#sprite/idle.acaciadata";
    server.add_catalog(
        TestCatalog::new()
            .with_entry(first, key, Vec::new())
            .with_entry(subasset, subkey, Vec::new()),
    );
    world.insert_resource(server);
    assert_eq!(crate::assets::id_for_key(&world, key).unwrap(), first);
    assert_eq!(crate::assets::id_for_key(&world, subkey).unwrap(), subasset);
    assert_eq!(resident_count(&world, Text::TYPE_NAME).unwrap(), 0);
    assert!(
        matches!(crate::assets::id_for_key(&world, "project://assets/missing.txt"),
        Err(AssetOpError::AssetKeyNotFound(missing)) if missing == "project://assets/missing.txt")
    );
    world
        .get_resource_mut::<AssetServer>()
        .unwrap()
        .add_catalog(TestCatalog::new().with_entry(replacement, key, Vec::new()));
    assert_eq!(crate::assets::id_for_key(&world, key).unwrap(), replacement);
}
