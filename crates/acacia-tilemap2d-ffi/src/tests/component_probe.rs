use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;
use acacia_tilemap::Tilemap2D;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;

const TILEMAP_2D_KIND: u32 = 61;

#[test]
fn registered_probe_exposes_the_2d_tilemap() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let tilemap = world.spawn();
    world.add_component(
        tilemap,
        Tilemap2D::default()
            .with_tileset_handle(Handle::new(AssetId::new()))
            .with_tile_data_handle(Handle::new(AssetId::new())),
    );
    let bare = world.spawn();

    assert_eq!(managed_component_exists(&world, tilemap, TILEMAP_2D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, bare, TILEMAP_2D_KIND), Some(false));
}
