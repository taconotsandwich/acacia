use acacia_ecs::{Component, World};
use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;
use acacia_water::{Buoyancy, WaterSurface};

const WATER_SURFACE_KIND: u32 = 78;
const BUOYANCY_KIND: u32 = 79;

fn assert_probe_exposes<T: Component + Default>(name: &'static str, kind: u32) {
    crate::register();
    let mut world = World::new();
    world.register_component::<T>(name);
    let owner = world.spawn();
    world.add_component(owner, T::default());
    let bare = world.spawn();

    assert_eq!(managed_component_exists(&world, owner, kind), Some(true));
    assert_eq!(managed_component_exists(&world, bare, kind), Some(false));
}

#[test]
fn registered_probe_exposes_the_water_surface() {
    assert_probe_exposes::<WaterSurface>("WaterSurface", WATER_SURFACE_KIND);
}

#[test]
fn registered_probe_exposes_the_buoyancy() {
    assert_probe_exposes::<Buoyancy>("Buoyancy", BUOYANCY_KIND);
}
