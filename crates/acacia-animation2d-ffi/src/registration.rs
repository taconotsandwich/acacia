use acacia_scripting_ffi::component_exists;

pub fn register() {
    struct Package;
    crate::commands::register();
    acacia_scripting_core::requested_assets::register::<Package>(&[
        <acacia_animation2d::SpriteAnimationClip as acacia_core::Asset>::TYPE_NAME,
    ]);
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe);
    crate::retain_domain_ffi_exports();
}

fn component_probe(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        36 => component_exists!(36, world, entity, acacia_animation2d::SpriteAnimator),
        _ => None,
    }
}
