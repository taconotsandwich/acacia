use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_ecs::World;
use acacia_loader::{AssetServer, Text, TextLoader};

use crate::assets::{AssetOpError, load_by_id, load_by_key, reload_from_bytes};

#[test]
fn asset_reload_ref_updates_loaded_asset() {
    let id = AssetId::new();
    let mut world = World::new();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    let handle = server.load_from_bytes::<Text>(id, b"before");
    assert_eq!(handle.state(), AssetState::Loaded);
    world.insert_resource(server);

    reload_from_bytes(&world, id, b"after").unwrap();

    let server = world.resource::<AssetServer>();
    let handle = server.get_handle::<Text>(id).expect("text handle should still exist");
    assert_eq!(handle.get().unwrap().text(), "after");
}

#[test]
fn a_load_carries_the_loader_refusal_back() {
    let mut world = World::new();
    world.insert_resource(AssetServer::new());

    let error = load_by_key(&world, "project://assets/texts/missing.txt").unwrap_err();
    assert!(
        matches!(
            &error,
            AssetOpError::Asset(acacia_loader::AssetError::NotFound(missing))
                if missing.contains("missing.txt")
        ),
        "{error}"
    );

    let id = AssetId::new();
    let error = load_by_id(&world, id).unwrap_err();
    assert!(
        matches!(
            &error,
            AssetOpError::Asset(acacia_loader::AssetError::NotFound(missing))
                if missing.contains(&id.to_string())
        ),
        "{error}"
    );
}

#[test]
fn an_operation_on_a_world_without_a_server_says_so() {
    let world = World::new();

    assert!(matches!(
        load_by_key(&world, "project://assets/texts/story.txt"),
        Err(AssetOpError::NoAssetServer)
    ));
    assert!(matches!(
        load_by_id(&world, AssetId::new()),
        Err(AssetOpError::NoAssetServer)
    ));
    assert!(matches!(
        reload_from_bytes(&world, AssetId::new(), b"after"),
        Err(AssetOpError::NoAssetServer)
    ));
}
