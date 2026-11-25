use acacia_ecs::{Component, World};
use acacia_environment::{Atmosphere, SkyCubemap, VolumetricClouds, VolumetricFog};
use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;

const ATMOSPHERE_KIND: u32 = 73;
const SKY_CUBEMAP_KIND: u32 = 74;
const VOLUMETRIC_CLOUDS_KIND: u32 = 75;
const VOLUMETRIC_FOG_KIND: u32 = 83;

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
fn registered_probe_exposes_the_atmosphere() {
    assert_probe_exposes::<Atmosphere>("Atmosphere", ATMOSPHERE_KIND);
}

#[test]
fn registered_probe_exposes_the_sky_cubemap() {
    assert_probe_exposes::<SkyCubemap>("SkyCubemap", SKY_CUBEMAP_KIND);
}

#[test]
fn registered_probe_exposes_the_volumetric_clouds() {
    assert_probe_exposes::<VolumetricClouds>("VolumetricClouds", VOLUMETRIC_CLOUDS_KIND);
}

#[test]
fn registered_probe_exposes_the_volumetric_fog() {
    assert_probe_exposes::<VolumetricFog>("VolumetricFog", VOLUMETRIC_FOG_KIND);
}
