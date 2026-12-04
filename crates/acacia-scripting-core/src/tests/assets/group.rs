use acacia_ecs::World;
use acacia_loader::AssetServer;

use crate::assets::{AssetOpError, dispose_group, group_error_count, group_total_count, preload_label};

#[test]
fn a_preloaded_label_tracks_its_group_until_disposed() {
    let mut world = World::new();
    world.insert_resource(AssetServer::new());

    let handle = preload_label(&world, "intro").unwrap();

    assert_ne!(handle, 0);
    assert_eq!(group_total_count(handle).unwrap(), 0);
    assert_eq!(group_error_count(handle).unwrap(), 0);
    dispose_group(handle).unwrap();
    assert!(matches!(
        group_total_count(handle),
        Err(AssetOpError::InvalidGroupHandle)
    ));
    assert!(matches!(dispose_group(handle), Err(AssetOpError::InvalidGroupHandle)));
}

#[test]
fn preloading_on_a_world_without_a_server_says_so() {
    let world = World::new();

    assert!(matches!(
        preload_label(&world, "intro"),
        Err(AssetOpError::NoAssetServer)
    ));
}
