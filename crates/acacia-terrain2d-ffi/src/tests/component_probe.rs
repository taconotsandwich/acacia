use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;
use acacia_terrain::terrain2d::Terrain2D;

const TERRAIN_2D_KIND: u32 = 80;

#[test]
fn registered_probe_exposes_the_2d_terrain() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<Terrain2D>("Terrain2D");
    let terrain = world.spawn();
    world.add_component(terrain, Terrain2D::default());
    let bare = world.spawn();

    assert_eq!(
        managed_component_exists(&world, terrain, TERRAIN_2D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, bare, TERRAIN_2D_KIND),
        Some(false)
    );
}
