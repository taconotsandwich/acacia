use acacia_cloth::ClothData;
use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;

const CLOTH_KIND: u32 = 11;

#[test]
fn registered_probe_exposes_the_cloth() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<ClothData>("Cloth");
    let cloth = world.spawn();
    world.add_component(cloth, ClothData::default());
    let bare = world.spawn();

    assert_eq!(
        managed_component_exists(&world, cloth, CLOTH_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, bare, CLOTH_KIND),
        Some(false)
    );
}
