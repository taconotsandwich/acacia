use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{Component, World};
use acacia_scripting_ffi::ffi::component_probe::{
    managed_component_enableable, register_component_probe,
};

pub fn register() {
    struct Package;
    crate::commands::register();
    register_component_probe::<Package>(component_probe);
    crate::retain_domain_ffi_exports();
}

fn component_probe(world: &World, entity: Entity, kind: u32) -> Option<(ComponentTypeId, bool)> {
    const _: () = assert!(
        <acacia_animation2d::Animator2D as Component>::ENABLEABLE
            == managed_component_enableable(36)
    );
    (kind == 36).then(|| {
        (
            ComponentTypeId::of::<acacia_animation2d::Animator2D>(),
            world
                .get_component::<acacia_animation2d::Animator2D>(entity)
                .is_some(),
        )
    })
}
