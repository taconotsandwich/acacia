use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_core::RectInt;
use acacia_loader::Handle;
use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;
use acacia_tilemap::Tilemap2D;

const TILEMAP_2D_KIND: u32 = 61;

#[test]
fn registered_probe_exposes_the_2d_tilemap() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let tilemap = world.spawn();
    world.add_component(
        tilemap,
        Tilemap2D::empty(
            Handle::new(AssetId::new()),
            Handle::new(AssetId::new()),
            RectInt::default(),
            SortLayer::new(0),
            SortOrder::new(0),
        ),
    );
    let bare = world.spawn();

    assert_eq!(managed_component_exists(&world, tilemap, TILEMAP_2D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, bare, TILEMAP_2D_KIND), Some(false));
}
